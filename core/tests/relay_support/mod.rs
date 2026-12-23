//! Общая обвязка тестов релея: временный профиль, фальшивые прокси на порту 0 и сам релей.
//! Порт 18765 не занимается никогда: на нём может работать настоящий AIRoute.
#![allow(dead_code)]

use airoute_core::config::{Config, ProxyEntry};
use airoute_core::proxy::parse_proxy;
use airoute_core::relay::Relay;
use airoute_core::singbox::Ports;
use airoute_core::stats::Stats;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

pub const OK_200: &str = "HTTP/1.1 200 Connection established\r\nProxy-Agent: airoute\r\n\r\n";

static SERIAL: Mutex<()> = Mutex::new(());

pub struct Home {
    pub dir: tempfile::TempDir,
    _serial: MutexGuard<'static, ()>,
}

/// Свой каталог настроек на время теста. AIROUTE_HOME общий для процесса, поэтому тесты идут по одному.
pub fn home() -> Home {
    let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("AIROUTE_HOME", dir.path());
    Home { dir, _serial: serial }
}

pub fn entry(id: &str, raw: &str) -> ProxyEntry {
    ProxyEntry { id: id.into(), name: format!("Прокси {id}"), proxy: parse_proxy(raw).unwrap() }
}

/// HTTP-прокси без пароля на этом порту.
pub fn plain(id: &str, port: u16) -> ProxyEntry {
    entry(id, &format!("127.0.0.1:{port}"))
}

/// Сохраняет настройки с этими прокси; активен первый.
pub fn save(proxies: Vec<ProxyEntry>) -> Config {
    let mut c = Config { active: proxies.first().map(|e| e.id.clone()).unwrap_or_default(), proxies, token: "tok".into(), ..Config::default() };
    c.failover = true;
    write(&c);
    c
}

/// Сохраняет настройки и ждёт, чтобы время изменения файла точно отличалось от прежнего.
pub fn write(c: &Config) {
    thread::sleep(Duration::from_millis(30));
    c.save().unwrap();
}

/// Порт, на котором никто не слушает.
pub fn dead_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Сервер на 127.0.0.1:0: каждое соединение обслуживается в своём потоке.
pub fn server(f: impl Fn(TcpStream) + Send + Sync + 'static) -> u16 {
    let ln = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ln.local_addr().unwrap().port();
    let f = Arc::new(f);
    thread::spawn(move || {
        for c in ln.incoming().flatten() {
            let f = f.clone();
            thread::spawn(move || f(c));
        }
    });
    port
}

/// Читает заголовок до пустой строки, не захватывая лишнего.
pub fn read_head(c: &mut TcpStream) -> String {
    let mut head = vec![];
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if c.read(&mut b).unwrap_or(0) == 0 {
            break;
        }
        head.push(b[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

pub fn read_exactly(c: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    c.read_exact(&mut b).unwrap();
    b
}

/// Всё до закрытия соединения (или до обрыва).
pub fn read_all(c: &mut TcpStream) -> Vec<u8> {
    let mut out = vec![];
    let _ = c.read_to_end(&mut out);
    out
}

pub fn echo(mut c: TcpStream) {
    let mut b = [0u8; 4096];
    while let Ok(n @ 1..) = c.read(&mut b) {
        if c.write_all(&b[..n]).is_err() {
            break;
        }
    }
}

/// HTTP-прокси, который отвечает 200 и возвращает всё присланное в туннель.
pub fn echo_upstream() -> u16 {
    server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        echo(c);
    })
}

/// Локальный SOCKS без пароля, как у sing-box: принимает любой адрес и возвращает всё присланное.
pub fn socks_upstream() -> u16 {
    server(|mut c| {
        assert_eq!(read_exactly(&mut c, 3), [5, 1, 0]);
        c.write_all(&[5, 0]).unwrap();
        let head = read_exactly(&mut c, 5);
        read_exactly(&mut c, head[4] as usize + 2);
        c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
        echo(c);
    })
}

/// HTTP-прокси, который на любой CONNECT отвечает этими байтами и закрывает соединение.
pub fn replying_upstream(reply: &'static str) -> u16 {
    server(move |mut c| {
        read_head(&mut c);
        let _ = c.write_all(reply.as_bytes());
    })
}

pub type Lines = Arc<Mutex<Vec<String>>>;

pub struct Running {
    pub port: u16,
    pub stats: Arc<Stats>,
    pub vless_ports: Ports,
    pub logs: Lines,
    pub switched: Lines,
}

/// Релей в своём потоке и на своём порту. `on_quit` — куда сообщать о просьбе закрыться.
pub fn relay_with(on_quit: Option<std::sync::mpsc::Sender<()>>) -> Running {
    let logs: Lines = Default::default();
    let switched: Lines = Default::default();
    let (l, sw) = (logs.clone(), switched.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = ln.local_addr().unwrap().port();
            let mut r = Relay::new(port, Arc::new(move |s| l.lock().unwrap().push(s)));
            r.on_switch = Some(Arc::new(move |id| sw.lock().unwrap().push(id)));
            if let Some(q) = on_quit {
                let q = Mutex::new(q);
                r.on_quit = Some(Arc::new(move || q.lock().unwrap().send(()).unwrap()));
            }
            tx.send((port, r.stats.clone(), r.vless_ports.clone())).unwrap();
            r.serve(ln).await;
        });
    });
    let (port, stats, vless_ports) = rx.recv().unwrap();
    Running { port, stats, vless_ports, logs, switched }
}

pub fn relay() -> Running {
    relay_with(None)
}

impl Running {
    pub fn client(&self) -> TcpStream {
        let s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
        s
    }

    /// Отправляет запрос и читает ответ целиком.
    pub fn request(&self, req: &[u8]) -> String {
        let mut c = self.client();
        c.write_all(req).unwrap();
        String::from_utf8(read_all(&mut c)).unwrap()
    }

    /// CONNECT до target; вторым значением — заголовок ответа.
    pub fn connect(&self, target: &str) -> (TcpStream, String) {
        let mut c = self.client();
        c.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes()).unwrap();
        let head = read_head(&mut c);
        (c, head)
    }
}

/// Ждёт условия, которое наступает в потоках релея.
pub fn eventually(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < Duration::from_secs(5), "не дождались: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}
