//! Локальный релей: HTTP-прокси на 127.0.0.1 без пароля, который передаёт
//! соединения вышестоящему прокси с логином и паролем и отдаёт /proxy.pac.

use crate::config::{build_pac, config_path, Config};
use crate::proxy::Proxy;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const RELAY_UA: &str = "AIRoute/2.0";

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

#[derive(Default)]
struct Cached {
    cfg: Option<Config>,
    mtime: Option<SystemTime>,
}

pub type Callback = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Clone)]
pub struct Relay {
    cache: Arc<Mutex<Cached>>,
    pub port: u16,
    log: Callback,
    /// Вызывается с id прокси, когда релей сам переключился на запасной.
    pub on_switch: Option<Callback>,
    /// Завершение проходит через владельца релея, чтобы вернуть настройки Windows.
    pub on_quit: Option<Arc<dyn Fn() + Send + Sync>>,
    pub stats: Arc<crate::stats::Stats>,
    /// Локальные порты sing-box для прокси vless: id -> порт.
    pub vless_ports: Arc<Mutex<std::collections::HashMap<String, u16>>>,
}

impl Relay {
    pub fn new(port: u16, log: Callback) -> Self {
        Relay { cache: Default::default(), port, log, on_switch: None, on_quit: None, stats: Default::default(), vless_ports: Default::default() }
    }

    /// Открывает туннель до target через активный прокси, а при сбое — через запасные.
    pub async fn tunnel(&self, target: &str) -> Result<(Box<dyn Stream>, crate::config::ProxyEntry), String> {
        let cfg = self.config();
        let order = cfg.upstream_order();
        if order.is_empty() {
            return Err("Прокси ещё не сохранён".into());
        }
        let mut last = String::new();
        for (i, e) in order.iter().enumerate() {
            match open_tunnel(&e.proxy, &self.vless_ports, &e.id, target, Duration::from_secs(if i == 0 { 20 } else { 12 })).await {
                Ok(s) => {
                    if i > 0 {
                        self.switch_active(&order[0].id, &e.id);
                    }
                    return Ok((s, e.clone()));
                }
                Err(err) => {
                    if i == 0 && order.len() > 1 {
                        self.logf(format!("{}: {err}, пробую запасной", e.name));
                    }
                    last = err;
                }
            }
        }
        Err(last)
    }

    /// Переключает активный прокси на запасной. Меняет только поле active и только если
    /// за это время активный не сменили вручную и запасной всё ещё есть в списке.
    fn switch_active(&self, was: &str, id: &str) {
        let r = Config::update(|c| Ok(switch_target(c, was, id)));
        match r {
            Ok((_, true)) => {
                self.logf(format!("переключился на запасной прокси {id}"));
                if let Some(cb) = &self.on_switch {
                    cb(id.to_string());
                }
            }
            Ok((_, false)) => {}
            Err(e) => self.logf(format!("не удалось сохранить переключение на запасной прокси: {e}")),
        }
    }

    fn config(&self) -> Config {
        let mut c = self.cache.lock().unwrap();
        let mt = std::fs::metadata(config_path()).and_then(|m| m.modified()).ok();
        if c.cfg.is_none() || mt != c.mtime {
            if let Ok(cfg) = Config::load() {
                c.cfg = Some(cfg);
                c.mtime = mt;
            }
        }
        c.cfg.clone().unwrap_or_default()
    }

    /// Есть ли что использовать: сохранён хотя бы один прокси.
    pub fn has_proxies(&self) -> bool {
        !self.config().proxies.is_empty()
    }

    fn logf(&self, s: String) {
        (self.log)(s)
    }

    pub async fn serve(self, ln: TcpListener) {
        self.logf(format!("служба: релей 127.0.0.1:{} запущен", self.port));
        loop {
            let Ok((sock, _)) = ln.accept().await else { continue };
            let r = self.clone();
            tokio::spawn(async move {
                let _ = sock.set_nodelay(true);
                if let Err(e) = r.handle(sock).await {
                    r.logf(e);
                }
            });
        }
    }

    async fn handle(&self, sock: TcpStream) -> Result<(), String> {
        let mut client = BufReader::new(sock);
        let head = read_head(&mut client).await?;
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        req.parse(&head).map_err(|e| format!("плохой запрос: {e}"))?;
        let method = req.method.unwrap_or("").to_string();
        let target = req.path.unwrap_or("").to_string();

        if method == "CONNECT" {
            let started = std::time::Instant::now();
            match self.tunnel(&target).await {
                Ok((mut up, via)) => {
                    client.get_mut().write_all(b"HTTP/1.1 200 Connection established\r\nProxy-Agent: airoute\r\n\r\n").await.map_err(|e| e.to_string())?;
                    // данные, которые клиент успел прислать вместе с CONNECT
                    let buffered = client.buffer().to_vec();
                    if !buffered.is_empty() {
                        up.write_all(&buffered).await.map_err(|e| e.to_string())?;
                    }
                    let mut sock = client.into_inner();
                    let guard = self.stats.open();
                    let (a, b) = tokio::io::copy_bidirectional(&mut sock, &mut up).await.unwrap_or((0, 0));
                    drop(guard);
                    self.stats.record(&target, &via.name, a + buffered.len() as u64, b, started.elapsed(), None);
                    Ok(())
                }
                Err(e) => {
                    self.logf(format!("CONNECT {target}: {e}"));
                    self.stats.record(&target, "", 0, 0, started.elapsed(), Some(e.clone()));
                    let code = if e.contains("логин") { 407 } else { 502 };
                    respond(client.get_mut(), code, &e).await
                }
            }
        } else if target.starts_with("http://") {
            // обычный HTTP: туннель до сайта и запрос в обычной форме
            let started = std::time::Instant::now();
            let u = url::Url::parse(&target).map_err(|e| e.to_string())?;
            let host = u.host_str().unwrap_or("").to_string();
            let hp = format!("{}:{}", host, u.port_or_known_default().unwrap_or(80));
            let mut path = u.path().to_string();
            if let Some(q) = u.query() {
                path = format!("{path}?{q}");
            }
            let mut out = format!("{method} {path} HTTP/1.1\r\n");
            for h in req.headers.iter() {
                let n = h.name.to_ascii_lowercase();
                if matches!(n.as_str(), "proxy-authorization" | "proxy-connection" | "connection" | "keep-alive") {
                    continue;
                }
                out.push_str(h.name);
                out.push_str(": ");
                out.push_str(&String::from_utf8_lossy(h.value));
                out.push_str("\r\n");
            }
            out.push_str("Connection: close\r\n\r\n");
            let (mut up, via) = match self.tunnel(&hp).await {
                Ok(x) => x,
                Err(e) => {
                    self.stats.record(&hp, "", 0, 0, started.elapsed(), Some(e.clone()));
                    let code = if e.contains("логин") { 407 } else { 502 };
                    return respond(client.get_mut(), code, &e).await;
                }
            };
            up.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
            let buffered = client.buffer().to_vec();
            if !buffered.is_empty() {
                up.write_all(&buffered).await.map_err(|e| e.to_string())?;
            }
            let mut sock = client.into_inner();
            let guard = self.stats.open();
            let (a, b) = tokio::io::copy_bidirectional(&mut sock, &mut up).await.unwrap_or((0, 0));
            drop(guard);
            self.stats.record(&hp, &via.name, a + out.len() as u64, b, started.elapsed(), None);
            Ok(())
        } else {
            let path = target.split('?').next().unwrap_or("");
            let cfg = self.config();
            match path {
                "/proxy.pac" | "/wpad.dat" => {
                    let body = build_pac(&cfg.domains(), self.port);
                    let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    client.get_mut().write_all(resp.as_bytes()).await.map_err(|e| e.to_string())
                }
                "/health" => {
                    let body = format!("airoute ok port={} proxy={}\n", self.port, !cfg.proxies.is_empty());
                    respond_raw(client.get_mut(), 200, &body).await
                }
                "/quit" => {
                    let tok = req.headers.iter().find(|h| h.name.eq_ignore_ascii_case("x-airoute-token")).map(|h| String::from_utf8_lossy(h.value).to_string());
                    if method == "POST" && !cfg.token.is_empty() && tok.as_deref() == Some(cfg.token.as_str()) {
                        let Some(quit) = self.on_quit.clone() else {
                            return respond_raw(client.get_mut(), 503, "shutdown unavailable").await;
                        };
                        respond_raw(client.get_mut(), 200, "bye").await?;
                        tokio::task::spawn_blocking(move || quit());
                        Ok(())
                    } else {
                        respond_raw(client.get_mut(), 403, "forbidden").await
                    }
                }
                _ => respond_raw(client.get_mut(), 404, "AIRoute relay").await,
            }
        }
    }
}

async fn read_head<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Vec<u8>, String> {
    let mut head = Vec::with_capacity(1024);
    loop {
        let n = tokio::time::timeout(Duration::from_secs(30), r.read_until(b'\n', &mut head))
            .await
            .map_err(|_| "клиент молчит".to_string())?
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("соединение закрыто".into());
        }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
            return Ok(head);
        }
        if head.len() > 64 * 1024 {
            return Err("слишком длинный заголовок".into());
        }
    }
}

async fn respond_raw<W: AsyncWrite + Unpin>(w: &mut W, code: u16, body: &str) -> Result<(), String> {
    let reason = match code {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        407 => "Proxy Authentication Required",
        _ => "Bad Gateway",
    };
    let extra = if code == 407 { "Proxy-Authenticate: Basic realm=\"upstream\"\r\n" } else { "" };
    let s = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    w.write_all(s.as_bytes()).await.map_err(|e| e.to_string())
}

async fn respond<W: AsyncWrite + Unpin>(w: &mut W, code: u16, body: &str) -> Result<(), String> {
    respond_raw(w, code, body).await
}

/// Соединение до вышестоящего прокси (с TLS, если он https://).
#[allow(deprecated)]
pub async fn dial_upstream(p: &Proxy) -> Result<Box<dyn Stream>, String> {
    let tcp = TcpStream::connect((p.host.as_str(), p.port))
        .await
        .map_err(|e| format!("нет связи с прокси {}: {e}", p.addr()))?;
    let _ = tcp.set_nodelay(true);
    if p.scheme == "https" {
        let mut roots = tokio_rustls::rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cfg = tokio_rustls::rustls::ClientConfig::builder_with_provider(Arc::new(tokio_rustls::rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let name = tokio_rustls::rustls::pki_types::ServerName::try_from(p.host.clone()).map_err(|e| e.to_string())?;
        let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
            .connect(name, tcp)
            .await
            .map_err(|e| format!("нет связи с прокси {} (TLS): {e}", p.addr()))?;
        return Ok(Box::new(tls));
    }
    Ok(Box::new(tcp))
}

/// Туннель CONNECT через вышестоящий прокси.
pub async fn connect_via(p: &Proxy, target: &str, timeout: Duration) -> Result<Box<dyn Stream>, String> {
    tokio::time::timeout(timeout, async {
        let mut up = dial_upstream(p).await?;
        let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nUser-Agent: {RELAY_UA}\r\n");
        if !p.user.is_empty() {
            req.push_str(&format!("Proxy-Authorization: {}\r\n", p.basic_auth()));
        }
        req.push_str("Proxy-Connection: Keep-Alive\r\n\r\n");
        up.write_all(req.as_bytes()).await.map_err(|e| format!("Прокси закрыл соединение: {e}"))?;
        // читаем ответ побайтно, чтобы не съесть начало туннеля
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            let n = up.read(&mut b).await.map_err(|e| format!("Прокси не ответил: {e}"))?;
            if n == 0 {
                return Err("Прокси закрыл соединение".to_string());
            }
            head.push(b[0]);
            if head.len() > 16 * 1024 {
                return Err("Прокси прислал странный ответ".into());
            }
        }
        let mut hs = [httparse::EMPTY_HEADER; 32];
        let mut resp = httparse::Response::new(&mut hs);
        resp.parse(&head).map_err(|e| format!("Прокси не ответил: {e}"))?;
        match resp.code.unwrap_or(0) {
            200..=299 => Ok(up),
            407 => Err("Прокси не принял логин или пароль".into()),
            c => Err(format!("Прокси отказал: {c} {}", resp.reason.unwrap_or(""))),
        }
    })
    .await
    .map_err(|_| "Прокси не ответил вовремя".to_string())?
}

/// Туннель через один прокси любого вида.
pub async fn open_tunnel(
    p: &Proxy,
    vless_ports: &Mutex<std::collections::HashMap<String, u16>>,
    id: &str,
    target: &str,
    timeout: Duration,
) -> Result<Box<dyn Stream>, String> {
    match p.scheme.as_str() {
        "socks5" => socks5_connect(&p.host, p.port, &p.user, &p.pass, target, timeout).await,
        "vless" => {
            let port = vless_ports.lock().unwrap().get(id).copied().ok_or("VLESS ещё не запущен (sing-box не стартовал)")?;
            socks5_connect("127.0.0.1", port, "", "", target, timeout).await
        }
        _ => connect_via(p, target, timeout).await,
    }
}

/// Соединение через SOCKS5 (с логином и паролем, если они есть).
pub async fn socks5_connect(host: &str, port: u16, user: &str, pass: &str, target: &str, timeout: Duration) -> Result<Box<dyn Stream>, String> {
    tokio::time::timeout(timeout, async {
        let mut s = TcpStream::connect((host, port)).await.map_err(|e| format!("нет связи с прокси {host}:{port}: {e}"))?;
        let _ = s.set_nodelay(true);
        let auth = !user.is_empty();
        let hello: &[u8] = if auth { &[5, 2, 0, 2] } else { &[5, 1, 0] };
        s.write_all(hello).await.map_err(|e| e.to_string())?;
        let mut r = [0u8; 2];
        s.read_exact(&mut r).await.map_err(|e| format!("Прокси не ответил: {e}"))?;
        if r[0] != 5 {
            return Err("это не SOCKS5-прокси".into());
        }
        match r[1] {
            0 => {}
            2 => {
                let mut m = vec![1, user.len() as u8];
                m.extend_from_slice(user.as_bytes());
                m.push(pass.len() as u8);
                m.extend_from_slice(pass.as_bytes());
                s.write_all(&m).await.map_err(|e| e.to_string())?;
                s.read_exact(&mut r).await.map_err(|e| e.to_string())?;
                if r[1] != 0 {
                    return Err("Прокси не принял логин или пароль".into());
                }
            }
            0xff if !auth => return Err("Прокси требует логин и пароль".into()),
            _ => return Err("Прокси не принял логин или пароль".into()),
        }
        let (th, tp) = target.rsplit_once(':').ok_or("плохой адрес")?;
        let th = th.trim_matches(|c| c == '[' || c == ']');
        let tp: u16 = tp.parse().map_err(|_| "плохой порт")?;
        let mut req = vec![5, 1, 0];
        match th.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(ip)) => {
                req.push(1);
                req.extend_from_slice(&ip.octets());
            }
            Ok(std::net::IpAddr::V6(ip)) => {
                req.push(4);
                req.extend_from_slice(&ip.octets());
            }
            Err(_) => {
                req.push(3);
                req.push(th.len() as u8);
                req.extend_from_slice(th.as_bytes());
            }
        }
        req.extend_from_slice(&tp.to_be_bytes());
        s.write_all(&req).await.map_err(|e| e.to_string())?;
        let mut h = [0u8; 4];
        s.read_exact(&mut h).await.map_err(|e| format!("Прокси не ответил: {e}"))?;
        if h[1] != 0 {
            let why = match h[1] {
                2 => "запрещено правилами прокси",
                3 => "сеть недоступна",
                4 => "сайт недоступен",
                5 => "соединение отклонено",
                _ => "ошибка",
            };
            return Err(format!("Прокси отказал: {why}"));
        }
        let skip = match h[3] {
            1 => 4,
            4 => 16,
            3 => {
                let mut l = [0u8; 1];
                s.read_exact(&mut l).await.map_err(|e| e.to_string())?;
                l[0] as usize
            }
            _ => 0,
        } + 2;
        let mut sink = vec![0u8; skip];
        s.read_exact(&mut sink).await.map_err(|e| e.to_string())?;
        Ok(Box::new(s) as Box<dyn Stream>)
    })
    .await
    .map_err(|_| "Прокси не ответил вовремя".to_string())?
}

/// Решает, можно ли переключиться на запасной прокси, и переключает в переданной копии настроек.
pub fn switch_target(c: &mut Config, was: &str, id: &str) -> bool {
    let current = c.active_proxy().map(|e| e.id.clone()).unwrap_or_default();
    if current != was || current == id || !c.proxies.iter().any(|e| e.id == id) {
        return false;
    }
    c.active = id.to_string();
    true
}

/// Выбирает порт: сохранённый, если свободен, иначе первый свободный из диапазона.
pub async fn pick_port(preferred: u16) -> Result<(TcpListener, u16), String> {
    let mut tries = vec![];
    if preferred > 0 {
        tries.push(preferred);
    }
    tries.extend(18765..18865);
    for p in tries {
        if let Ok(ln) = TcpListener::bind(("127.0.0.1", p)).await {
            return Ok((ln, p));
        }
    }
    Err("Не нашлось свободного порта для релея.".into())
}

/// Просит работающую копию штатно закрыться. true — она приняла просьбу.
pub fn request_quit(port: u16, token: &str) -> bool {
    use std::io::{Read, Write};
    if port == 0 || token.is_empty() {
        return false;
    }
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(800)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    if s.write_all(format!("POST /quit HTTP/1.1\r\nHost: 127.0.0.1\r\nX-AIRoute-Token: {token}\r\n\r\n").as_bytes()).is_err() {
        return false;
    }
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    buf.starts_with("HTTP/1.1 200") && buf.contains("bye")
}

/// Отвечает ли наш релей на порту.
pub fn relay_alive(port: u16) -> bool {
    use std::io::{Read, Write};
    if port == 0 {
        return false;
    }
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(800)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    if s.write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").is_err() {
        return false;
    }
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    buf.contains("airoute ok")
}
