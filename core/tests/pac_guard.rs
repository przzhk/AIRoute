//! Сторож автонастройки: что получает браузер, открытый, пока программа мертва.

mod relay_support;

use airoute_core::relay::{guard_serves, relay_alive, request_quit, stand_in};
use airoute_core::route::{build_pac, Rules};
use relay_support::*;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

struct Guard {
    port: u16,
    /// Указывает ли Windows на PAC этого порта.
    announced: Arc<AtomicBool>,
    done: mpsc::Receiver<()>,
}

impl Guard {
    fn start(port: u16) -> Guard {
        let announced = Arc::new(AtomicBool::new(true));
        let (tx, done) = mpsc::channel();
        let ours = announced.clone();
        std::thread::spawn(move || {
            stand_in(port, move || ours.load(Ordering::SeqCst));
            let _ = tx.send(());
        });
        Guard { port, announced, done }
    }

    fn request(&self, req: &[u8]) -> String {
        use std::io::Write;
        let mut c = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        c.write_all(req).unwrap();
        String::from_utf8(read_all(&mut c)).unwrap()
    }

    fn finished(&self) -> bool {
        self.done.recv_timeout(Duration::from_secs(5)).is_ok()
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// Было: после сбоя PAC не отдавал никто, и браузер, открытый в это время, шёл на сайты ИИ напрямую.
#[test]
fn guard_serves_the_same_pac_and_opens_nothing() {
    let _home = home();
    // рабочий прокси в настройках есть, но сторож им не пользуется: он только не пускает напрямую
    let c = save(vec![plain("a", echo_upstream())]);
    let guard = Guard::start(free_port());
    eventually("сторож отвечает", || guard_serves(guard.port));
    let pac = guard.request(b"GET /proxy.pac?v=5 HTTP/1.1\r\n\r\n");
    assert!(pac.starts_with("HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\n"), "{pac}");
    assert!(pac.ends_with(&build_pac(&Rules::new(&c), guard.port)), "{pac}");
    for req in [&b"CONNECT claude.ai:443 HTTP/1.1\r\n\r\n"[..], b"GET http://claude.ai/ HTTP/1.1\r\nHost: claude.ai\r\n\r\n",
                b"POST http://claude.ai/ HTTP/1.1\r\nContent-Length: 4\r\n\r\nbody"] {
        assert!(guard.request(req).starts_with("HTTP/1.1 502 "), "{}", String::from_utf8_lossy(req));
    }
    assert!(!relay_alive(guard.port), "сторож не выдаёт себя за рабочий релей");
}

#[test]
fn guard_gives_the_port_back_to_a_restarted_program() {
    let _home = home();
    let token = save(vec![plain("a", 1)]).token;
    let guard = Guard::start(free_port());
    eventually("сторож отвечает", || guard_serves(guard.port));
    assert!(!request_quit(guard.port, "bad"));
    assert!(request_quit(guard.port, &token));
    assert!(guard.finished());
    TcpListener::bind(("127.0.0.1", guard.port)).expect("порт свободен сразу после ухода сторожа");
}

#[test]
fn guard_leaves_when_windows_no_longer_points_at_it() {
    let _home = home();
    save(vec![plain("a", 1)]);
    let guard = Guard::start(free_port());
    eventually("сторож отвечает", || guard_serves(guard.port));
    guard.announced.store(false, Ordering::SeqCst);
    assert!(guard.finished());
}

/// Программа ещё умирает и держит порт: сторож дожидается его, а не уходит.
#[test]
fn guard_waits_for_the_port_of_the_dying_program() {
    let _home = home();
    save(vec![plain("a", 1)]);
    let dying = TcpListener::bind("127.0.0.1:0").unwrap();
    let guard = Guard::start(dying.local_addr().unwrap().port());
    std::thread::sleep(Duration::from_millis(300));
    drop(dying);
    eventually("сторож отвечает", || guard_serves(guard.port));
}
