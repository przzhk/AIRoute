//! Разговор с вышестоящим прокси: HTTP(S) CONNECT и SOCKS5.

use super::streams::with_prefix;
use crate::lock;
use crate::proxy::{Kind, Proxy};
use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::rustls::{crypto::ring, pki_types::ServerName, ClientConfig, RootCertStore};

const RELAY_UA: &str = "AIRoute/2.0";

/// Ответ прокси на CONNECT длиннее этого — уже не ответ прокси.
const REPLY_LIMIT: usize = 16 * 1024;

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

/// Почему не открылся туннель. От вида зависит код ответа клиенту.
#[derive(Debug)]
pub(crate) enum TunnelError {
    /// Прокси не принял или требует логин и пароль: клиенту — 407.
    Auth(&'static str),
    /// Прокси ответил, но этот туннель открывать не стал.
    Denied(String),
    Other(String),
}

const BAD_LOGIN: TunnelError = TunnelError::Auth("Прокси не принял логин или пароль");

impl TunnelError {
    pub(super) fn status(&self) -> u16 {
        match self {
            TunnelError::Auth(_) => 407,
            TunnelError::Denied(_) | TunnelError::Other(_) => 502,
        }
    }

    /// Прокси сам ответил отказом, а не пропал.
    pub(crate) fn answered(&self) -> bool {
        !matches!(self, TunnelError::Other(_))
    }
}

impl fmt::Display for TunnelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TunnelError::Auth(text) => f.write_str(text),
            TunnelError::Denied(text) | TunnelError::Other(text) => f.write_str(text),
        }
    }
}

impl From<String> for TunnelError {
    fn from(text: String) -> Self {
        TunnelError::Other(text)
    }
}

impl From<&str> for TunnelError {
    fn from(text: &str) -> Self {
        TunnelError::Other(text.to_string())
    }
}

fn io_text(e: std::io::Error) -> TunnelError {
    TunnelError::Other(e.to_string())
}

fn no_reply(e: impl fmt::Display) -> TunnelError {
    TunnelError::Other(format!("Прокси не ответил: {e}"))
}

/// Отправляет всё и проталкивает дальше: у TLS запись без flush может остаться в буфере.
pub(super) async fn send(w: &mut (impl AsyncWrite + Unpin + ?Sized), data: &[u8]) -> std::io::Result<()> {
    w.write_all(data).await?;
    w.flush().await
}

/// Туннель через один прокси любого вида.
pub async fn open_tunnel(p: &Proxy, singbox_ports: &Mutex<HashMap<String, u16>>, id: &str, target: &str, timeout: Duration) -> Result<Box<dyn Stream>, String> {
    open(p, singbox_ports, id, target, timeout).await.map_err(|e| e.to_string())
}

pub(super) async fn open(p: &Proxy, singbox_ports: &Mutex<HashMap<String, u16>>, id: &str, target: &str, timeout: Duration) -> Result<Box<dyn Stream>, TunnelError> {
    let attempt = async {
        if p.via_singbox() {
            // через локальный SOCKS своего sing-box
            let port = lock(singbox_ports).get(id).copied().ok_or("Прокси ещё не запущен (sing-box не стартовал)")?;
            socks5("127.0.0.1", port, "", "", target).await
        } else if p.kind() == Kind::Socks5 {
            socks5(&p.host, p.port, &p.user, &p.pass, target).await
        } else {
            http_connect(p, target).await
        }
    };
    tokio::time::timeout(timeout, attempt).await.map_err(|_| TunnelError::from("Прокси не ответил вовремя"))?
}

/// Один на все соединения: так TLS-сессии с прокси возобновляются без полного рукопожатия.
// ring без постквантовых алгоритмов помечен устаревшим; поставщик оставлен прежним намеренно
#[allow(deprecated)]
fn tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let builder = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()));
            let builder = builder.with_safe_default_protocol_versions().expect("ring поддерживает TLS 1.2 и 1.3");
            Arc::new(builder.with_root_certificates(roots).with_no_client_auth())
        })
        .clone()
}

/// TLS поверх открытого туннеля: так связь спрашивает службы о стране.
pub(crate) async fn tls(stream: Box<dyn Stream>, host: &str) -> Result<Box<dyn Stream>, String> {
    let name = ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let tls = tokio_rustls::TlsConnector::from(tls_config()).connect(name, stream).await;
    Ok(Box::new(tls.map_err(|e| e.to_string())?))
}

/// Кому отказ в соединении нужен раньше, чем о нём скажет Windows: та после отказа (порт закрыт) пробует ещё две секунды.
#[derive(Clone)]
enum Hurry {
    /// Проба связи: ждать этого ей нельзя, отказ и есть ответ.
    Probe,
    /// Соединение программы: связь узнаёт об отказе сразу, а само оно дожидается обычных повторов.
    Tell(Arc<dyn Fn() + Send + Sync>),
}

tokio::task_local! {
    static HURRY: Hurry;
}

/// Туннель для пробы связи.
pub(crate) async fn probe_tunnel(p: &Proxy, singbox_ports: &Mutex<HashMap<String, u16>>, id: &str, target: &str, timeout: Duration) -> Result<Box<dyn Stream>, TunnelError> {
    HURRY.scope(Hurry::Probe, open(p, singbox_ports, id, target, timeout)).await
}

/// Соединение, отказ в котором виден сразу: для пустого соединения связи с прокси.
pub(crate) async fn probe_connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    HURRY.scope(Hurry::Probe, connect(host, port)).await
}

/// Выполняет `opening`; если прокси отказал в соединении, `refused` зовётся тут же, не дожидаясь повторов.
pub(crate) async fn telling<T>(refused: Arc<dyn Fn() + Send + Sync>, opening: impl std::future::Future<Output = T>) -> T {
    HURRY.scope(Hurry::Tell(refused), opening).await
}

async fn connect(host: &str, port: u16) -> std::io::Result<TcpStream> {
    if let Ok(hurry) = HURRY.try_with(Hurry::clone) {
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
        match (connect_once(&addrs).await, hurry) {
            (Once::Open(stream), _) => return Ok(stream),
            (Once::Refused(e), Hurry::Probe) => return Err(e),
            (Once::Refused(_), Hurry::Tell(refused)) => refused(),
            (Once::Unclear, _) => {}
        }
    }
    TcpStream::connect((host, port)).await
}

enum Once {
    Open(TcpStream),
    /// Отказали все адреса.
    Refused(std::io::Error),
    /// Потерялся пакет, адрес недоступен или Windows не умеет не повторять: нужен обычный путь, с повторами.
    Unclear,
}

/// По одной попытке на каждый адрес, без повторов.
async fn connect_once(addrs: &[SocketAddr]) -> Once {
    let mut refused = None;
    let mut unclear = false;
    for &addr in addrs {
        let Ok(socket) = (if addr.is_ipv4() { TcpSocket::new_v4() } else { TcpSocket::new_v6() }) else { return Once::Unclear };
        if !refuse_at_once(&socket) {
            return Once::Unclear;
        }
        match socket.connect(addr).await {
            Ok(stream) => return Once::Open(stream),
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => refused = Some(e),
            Err(_) => unclear = true,
        }
    }
    refused.filter(|_| !unclear).map_or(Once::Unclear, Once::Refused)
}

/// Просит Windows не повторять попытку соединиться. false — не умеет.
#[cfg(windows)]
fn refuse_at_once(socket: &TcpSocket) -> bool {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{WSAIoctl, SIO_TCP_INITIAL_RTO, SOCKET, TCP_INITIAL_RTO_PARAMETERS};
    // TCP_INITIAL_RTO_UNSPECIFIED_RTT и TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS из mstcpip.h
    let wish = TCP_INITIAL_RTO_PARAMETERS { Rtt: u16::MAX, MaxSynRetransmissions: u8::MAX - 1 };
    let mut returned = 0;
    let size = std::mem::size_of_val(&wish) as u32;
    // SAFETY: сокет жив, а Windows только читает `wish` и пишет `returned` до возврата из вызова
    let done = unsafe { WSAIoctl(SOCKET(socket.as_raw_socket() as usize), SIO_TCP_INITIAL_RTO, Some(std::ptr::from_ref(&wish).cast()), size, None, 0, &mut returned, None, None) };
    done == 0
}

#[cfg(not(windows))]
fn refuse_at_once(_: &TcpSocket) -> bool {
    true
}

/// Соединение до вышестоящего прокси (с TLS, если он https://).
async fn dial(p: &Proxy) -> Result<Box<dyn Stream>, TunnelError> {
    let unreachable = |e: std::io::Error| TunnelError::Other(format!("нет связи с прокси {}: {e}", p.addr()));
    let tcp = connect(&p.host, p.port).await.map_err(unreachable)?;
    let _ = tcp.set_nodelay(true);
    if p.kind() != Kind::Https {
        return Ok(Box::new(tcp));
    }
    let name = ServerName::try_from(p.host.clone()).map_err(|e| TunnelError::Other(e.to_string()))?;
    let tls = tokio_rustls::TlsConnector::from(tls_config()).connect(name, tcp).await;
    Ok(Box::new(tls.map_err(|e| TunnelError::Other(format!("нет связи с прокси {} (TLS): {e}", p.addr())))?))
}

/// Туннель CONNECT через HTTP(S)-прокси.
async fn http_connect(p: &Proxy, target: &str) -> Result<Box<dyn Stream>, TunnelError> {
    let mut up = dial(p).await?;
    let auth = if p.user.is_empty() { String::new() } else { format!("Proxy-Authorization: {}\r\n", p.basic_auth()) };
    let request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nUser-Agent: {RELAY_UA}\r\n{auth}Proxy-Connection: Keep-Alive\r\n\r\n");
    send(&mut up, request.as_bytes()).await.map_err(|e| TunnelError::Other(format!("Прокси закрыл соединение: {e}")))?;
    let (head, early) = read_reply(&mut up).await?;
    check_reply(&head)?;
    Ok(with_prefix(up, early))
}

/// Читает ответ прокси порциями. Всё после пустой строки — уже начало туннеля, оно возвращается отдельно.
async fn read_reply(up: &mut (impl AsyncRead + Unpin)) -> Result<(Vec<u8>, Vec<u8>), TunnelError> {
    let mut head = Vec::with_capacity(1024);
    loop {
        let seen = head.len();
        if up.read_buf(&mut head).await.map_err(no_reply)? == 0 {
            return Err("Прокси закрыл соединение".into());
        }
        // пустая строка могла разорваться между порциями
        let from = seen.saturating_sub(3);
        match head[from..].windows(4).position(|w| w == b"\r\n\r\n").map(|i| from + i + 4) {
            Some(end) if end <= REPLY_LIMIT => {
                let early = head.split_off(end);
                return Ok((head, early));
            }
            None if head.len() <= REPLY_LIMIT => {}
            _ => return Err("Прокси прислал странный ответ".into()),
        }
    }
}

fn check_reply(head: &[u8]) -> Result<(), TunnelError> {
    let mut headers = [httparse::EMPTY_HEADER; 32];
    let mut reply = httparse::Response::new(&mut headers);
    reply.parse(head).map_err(no_reply)?;
    match reply.code.unwrap_or(0) {
        200..=299 => Ok(()),
        407 => Err(BAD_LOGIN),
        code => Err(TunnelError::Denied(format!("Прокси отказал: {code} {}", reply.reason.unwrap_or("")))),
    }
}

/// Соединение через SOCKS5 (с логином и паролем, если они есть).
async fn socks5(host: &str, port: u16, user: &str, pass: &str, target: &str) -> Result<Box<dyn Stream>, TunnelError> {
    let unreachable = |e: std::io::Error| TunnelError::Other(format!("нет связи с прокси {host}:{port}: {e}"));
    let mut s = connect(host, port).await.map_err(unreachable)?;
    let _ = s.set_nodelay(true);
    socks5_greet(&mut s, user, pass).await?;
    s.write_all(&socks5_request(target)?).await.map_err(io_text)?;
    socks5_reply(&mut s).await?;
    Ok(Box::new(s))
}

/// Приветствие и, если прокси попросит, логин с паролем.
async fn socks5_greet(s: &mut TcpStream, user: &str, pass: &str) -> Result<(), TunnelError> {
    let auth = !user.is_empty();
    let hello: &[u8] = if auth { &[5, 2, 0, 2] } else { &[5, 1, 0] };
    s.write_all(hello).await.map_err(io_text)?;
    let mut reply = [0u8; 2];
    s.read_exact(&mut reply).await.map_err(no_reply)?;
    if reply[0] != 5 {
        return Err("это не SOCKS5-прокси".into());
    }
    match reply[1] {
        0 => Ok(()),
        2 => {
            let (Ok(user_len), Ok(pass_len)) = (u8::try_from(user.len()), u8::try_from(pass.len())) else {
                return Err(TunnelError::Auth("слишком длинный логин или пароль"));
            };
            let message = [&[1, user_len], user.as_bytes(), &[pass_len], pass.as_bytes()].concat();
            s.write_all(&message).await.map_err(io_text)?;
            s.read_exact(&mut reply).await.map_err(io_text)?;
            if reply[1] != 0 {
                return Err(BAD_LOGIN);
            }
            Ok(())
        }
        0xff if !auth => Err(TunnelError::Auth("Прокси требует логин и пароль")),
        _ => Err(BAD_LOGIN),
    }
}

/// Запрос «соедини с target»: адрес IPv4, IPv6 или имя.
fn socks5_request(target: &str) -> Result<Vec<u8>, TunnelError> {
    let (host, port) = target.rsplit_once(':').ok_or("плохой адрес")?;
    let host = host.trim_matches(|c| c == '[' || c == ']');
    let port: u16 = port.parse().map_err(|_| "плохой порт")?;
    let mut request = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            let len = u8::try_from(host.len()).map_err(|_| "слишком длинный адрес")?;
            request.extend_from_slice(&[3, len]);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend_from_slice(&port.to_be_bytes());
    Ok(request)
}

/// Ответ на запрос соединения. Адрес в ответе не нужен, но его надо дочитать: дальше идёт туннель.
async fn socks5_reply(s: &mut TcpStream) -> Result<(), TunnelError> {
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await.map_err(no_reply)?;
    if head[1] != 0 {
        let why = match head[1] {
            2 => "запрещено правилами прокси",
            3 => "сеть недоступна",
            4 => "сайт недоступен",
            5 => "соединение отклонено",
            _ => "ошибка",
        };
        return Err(TunnelError::Denied(format!("Прокси отказал: {why}")));
    }
    let address = match head[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(s.read_u8().await.map_err(io_text)?),
        _ => 0,
    };
    // адрес и порт
    s.read_exact(&mut vec![0u8; address + 2]).await.map_err(io_text)?;
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;

    fn closed() -> SocketAddr {
        std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
    }

    /// Было: связь узнавала об отказе через две секунды, когда Windows заканчивала повторы.
    #[tokio::test]
    async fn a_refusal_is_told_at_once_and_the_program_still_gets_the_retries() {
        let addr = closed();
        let (started, told) = (Instant::now(), Arc::new(AtomicU64::new(0)));
        let hear = {
            let told = told.clone();
            Arc::new(move || told.store(1 + started.elapsed().as_millis() as u64, Ordering::SeqCst))
        };
        // порт откроется, пока Windows повторяет попытки
        let opens = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
            listener.accept().await.map(drop)
        });
        telling(hear, connect("127.0.0.1", addr.port())).await.unwrap();
        opens.await.unwrap().unwrap();
        let told = told.load(Ordering::SeqCst);
        assert!((1..250).contains(&told), "отказ услышан через {told} мс");
    }

    /// Было: хватало отказа первого адреса. localhost — это ::1 и 127.0.0.1, а прокси на этом компьютере слушает обычно один.
    #[tokio::test]
    async fn one_refusing_address_of_two_is_not_a_refusal() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap();
        assert!(matches!(connect_once(&[closed(), open]).await, Once::Open(_)));
        assert!(matches!(connect_once(&[closed(), closed()]).await, Once::Refused(_)));
    }
}
