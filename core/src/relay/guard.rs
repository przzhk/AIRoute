//! Замена релея на время, пока программы нет (сбой, «Снять задачу»), а Windows всё ещё указывает на её PAC: занимает
//! порт релея и отдаёт тот же PAC. Без этого браузер, открытый в это время, не получил бы файл и пошёл бы на сайты ИИ
//! напрямую. Сами сайты не открывает: до следующего запуска программы они отвечают ошибкой прокси.
//! Работает в процессе-стороже (airoute_core::freeze::guard), поэтому без tokio и релея: только стандартная библиотека.

use crate::config::Config;
use crate::route::{build_pac, Rules};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HEAD_LIMIT: usize = 64 * 1024;
/// Больше одновременных соединений не бывает без злого умысла: лишние ждут своей очереди.
const THREADS: usize = 64;
const CLOSED: &str = "Локальный релей AIRoute сейчас не работает. Если окна AIRoute нет, откройте программу.";

struct Shared {
    port: u16,
    /// Последние прочитанные настройки: повреждённый на ходу файл не должен менять правила.
    cfg: Mutex<Config>,
    leave: Sender<()>,
}

/// Подменяет пропавшую программу на порту `port`. `announced` — указывает ли Windows на PAC этого порта.
/// Возвращается, когда порт попросила новая копия программы (POST /quit), когда Windows больше не указывает
/// на этот PAC или когда порт уже занят другой копией.
pub fn stand_in(port: u16, announced: impl Fn() -> bool) {
    let Some(listener) = claim(port, &announced) else { return };
    let (leave, asked) = channel();
    let shared = Arc::new(Shared { port, cfg: Mutex::new(Config::load().unwrap_or_default()), leave });
    let stop = Arc::new(AtomicBool::new(false));
    let accepting = {
        let (shared, stop) = (shared.clone(), stop.clone());
        std::thread::spawn(move || accept(&listener, &shared, &stop))
    };
    while asked.recv_timeout(Duration::from_secs(1)).is_err() && announced() {}
    stop.store(true, Ordering::SeqCst);
    // accept ждёт соединения: будим его своим
    let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500));
    // слушатель закрывается вместе с потоком, и порт сразу свободен
    let _ = accepting.join();
    // уже начатые ответы успевают уйти
    let until = Instant::now() + Duration::from_millis(300);
    while Arc::strong_count(&shared) > 1 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Порт освобождается чуть позже, чем становится видно, что программы нет: пробуем часто, чтобы промежуток
/// без PAC был как можно короче.
fn claim(port: u16, announced: &impl Fn() -> bool) -> Option<TcpListener> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) && announced() {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            return Some(listener);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>, stop: &AtomicBool) {
    for incoming in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(client) = incoming else {
            // кончились сокеты или память: без паузы цикл занял бы целое ядро
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if Arc::strong_count(shared) > THREADS {
            serve(client, shared);
            continue;
        }
        let shared = shared.clone();
        let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || serve(client, &shared));
    }
}

fn serve(mut client: TcpStream, shared: &Shared) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(5)));
    let Some(head) = read_head(&mut client) else { return };
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    // CONNECT и запрос в абсолютной форме: это поход на сайт, а не к нам
    if !target.starts_with('/') {
        reply(&mut client, "502 Bad Gateway", &text_headers(), CLOSED);
        drain(client);
        return;
    }
    let cfg = {
        let mut kept = crate::lock(&shared.cfg);
        if let Ok(fresh) = Config::load() {
            *kept = fresh;
        }
        kept.clone()
    };
    match target.split('?').next().unwrap_or("") {
        "/proxy.pac" | "/wpad.dat" => {
            let headers = "Content-Type: application/x-ns-proxy-autoconfig\r\nCache-Control: no-store\r\n";
            reply(&mut client, "200 OK", headers, &build_pac(&Rules::new(&cfg), shared.port));
        }
        "/health" => {
            let body = format!("airoute guard port={} proxy={}\n", shared.port, !cfg.proxies.is_empty());
            reply(&mut client, "200 OK", &text_headers(), &body);
        }
        "/quit" => {
            let token = lines.filter_map(|l| l.split_once(':')).find(|(name, _)| name.eq_ignore_ascii_case("x-airoute-token"));
            if method != "POST" || cfg.token.is_empty() || token.map(|(_, v)| v.trim()) != Some(cfg.token.as_str()) {
                reply(&mut client, "403 Forbidden", &text_headers(), "forbidden");
            } else {
                reply(&mut client, "200 OK", &text_headers(), "bye");
                let _ = shared.leave.send(());
            }
        }
        _ => reply(&mut client, "404 Not Found", &text_headers(), "AIRoute relay"),
    }
}

/// Заголовок запроса целиком. Пришедшее после него не нужно: тело выбросит `drain`.
fn read_head(client: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    let started = Instant::now();
    while head.len() < HEAD_LIMIT && started.elapsed() < Duration::from_secs(10) {
        let n = client.read(&mut buf).ok().filter(|&n| n > 0)?;
        head.extend_from_slice(&buf[..n]);
        if let Some(end) = head.windows(4).position(|w| w == b"\r\n\r\n") {
            head.truncate(end);
            return Some(String::from_utf8_lossy(&head).into_owned());
        }
    }
    None
}

fn text_headers() -> String {
    "Content-Type: text/plain; charset=utf-8\r\n".into()
}

fn reply(client: &mut TcpStream, status: &str, headers: &str, body: &str) {
    let s = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = client.write_all(s.as_bytes());
}

/// Тело запроса дочитывается и выбрасывается: если закрыть соединение с непрочитанными данными,
/// Windows обрывает его, и клиент вместо ответа видит сброс.
fn drain(mut client: TcpStream) {
    let _ = client.shutdown(Shutdown::Write);
    let _ = client.set_read_timeout(Some(Duration::from_millis(200)));
    let until = Instant::now() + Duration::from_secs(1);
    let mut buf = [0u8; 4096];
    let mut total = 0;
    while total < 1024 * 1024 && Instant::now() < until {
        match client.read(&mut buf) {
            Ok(n) if n > 0 => total += n,
            _ => break,
        }
    }
}
