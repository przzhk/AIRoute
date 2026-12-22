//! Исправленные ошибки сетевой части: каждый тест падал на прежнем коде. Номера — из разбора релея.

mod relay_support;

use airoute_core::config::Config;
use airoute_core::proxy::{parse_proxy, Proxy};
use airoute_core::relay::{open_tunnel, Relay};
use airoute_core::vless::parse_vless;
use relay_support::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// C1: всё после «&» в логине, пароле и имени VLESS молча отрезалось.
#[test]
fn ampersand_is_kept_in_password_login_and_vless_name() {
    let p = parse_proxy("u&x:pa&ss@1.2.3.4:8000").unwrap();
    assert_eq!((p.user.as_str(), p.pass.as_str()), ("u&x", "pa&ss"));
    let p = parse_proxy("http://u:a+b%26c=d@1.2.3.4:8000").unwrap();
    assert_eq!(p.pass, "a+b&c=d");
    let v = parse_vless("vless://bf000d23-0752-40b4-affe-68f7707a9661@h.example.com:443#A&B").unwrap();
    assert_eq!(v.name, "A&B");
}

/// C2: у соединения, оборванного с ошибкой, трафик записывался как 0/0.
#[test]
fn traffic_of_a_connection_broken_by_a_reset_is_still_counted() {
    let _home = home();
    let up = server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let got = read_exactly(&mut c, 5);
        c.write_all(&got).unwrap();
        // непрочитанные данные при закрытии сокета — это RST, а не обычное закрытие
        std::thread::sleep(Duration::from_millis(300));
    });
    save(vec![plain("a", up)]);
    let r = relay();
    let (mut c, _) = r.connect("x.example.com:443");
    c.write_all(b"12345").unwrap();
    assert_eq!(read_exactly(&mut c, 5), b"12345");
    c.write_all(b"never read").unwrap();
    read_all(&mut c);
    eventually("запись в журнале", || !r.stats.snapshot().log.is_empty());
    let s = r.stats.snapshot();
    assert_eq!((s.log[0].up, s.log[0].down, s.total_up, s.total_down), (15, 5, 15, 5));
    assert_eq!(s.log[0].error, None, "обрыв туннеля по-прежнему не считается ошибкой");
}

/// C6: сохранение переключения и on_switch занимали рабочий поток tokio.
#[test]
fn switching_to_a_backup_does_not_block_the_async_worker() {
    let _home = home();
    save(vec![plain("dead", dead_port()), plain("good", echo_upstream())]);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let ticks: Arc<AtomicU32> = Default::default();
        let during_switch: Arc<AtomicU32> = Default::default();
        let (t, d) = (ticks.clone(), during_switch.clone());
        let mut r = Relay::new(0, Arc::new(|_| {}));
        r.on_switch = Some(Arc::new(move |_| {
            let before = t.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(300));
            d.store(t.load(Ordering::SeqCst) - before, Ordering::SeqCst);
        }));
        let ticker = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(10)).await;
                ticks.fetch_add(1, Ordering::SeqCst);
            }
        });
        r.tunnel("x.test:1").await.unwrap();
        ticker.abort();
        assert!(during_switch.load(Ordering::SeqCst) >= 3, "пока шло переключение, другие задачи стояли");
    });
    assert_eq!(Config::load().unwrap().active, "good");
}

/// C7: заголовок без перевода строки накапливался в памяти без ограничения.
#[test]
fn endless_header_line_is_cut_off_at_the_limit() {
    let _home = home();
    let r = relay();
    let mut c = r.client();
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let _ = c.write_all(&vec![b'a'; 200_000]);
    let mut b = [0u8; 1];
    match c.read(&mut b) {
        Ok(0) => {}
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset || e.kind() == std::io::ErrorKind::ConnectionAborted => {}
        other => panic!("релей не закрыл соединение: {other:?}"),
    }
    eventually("строка журнала", || r.logs.lock().unwrap().iter().any(|l| l == "слишком длинный заголовок"));
}

/// Прокси, который складывает всё, что пришло в туннель после CONNECT, пока не наберёт заголовок и тело.
fn capture(body: usize) -> (u16, Arc<Mutex<Vec<u8>>>) {
    let seen: Arc<Mutex<Vec<u8>>> = Default::default();
    let s = seen.clone();
    let port = server(move |mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let mut got = vec![];
        let mut b = [0u8; 4096];
        while !got.windows(4).position(|w| w == b"\r\n\r\n").is_some_and(|i| got.len() >= i + 4 + body) {
            match c.read(&mut b) {
                Ok(0) | Err(_) => return,
                Ok(n) => got.extend_from_slice(&b[..n]),
            }
        }
        *s.lock().unwrap() = got;
        c.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
    });
    (port, seen)
}

/// C8: тело, пришедшее вместе с заголовком, не входило в «отправлено».
#[test]
fn plain_http_upload_counts_the_body_sent_with_the_head() {
    let _home = home();
    let (up, seen) = capture(10);
    save(vec![plain("a", up)]);
    let r = relay();
    r.request(b"POST http://example.test/ HTTP/1.1\r\nContent-Length: 10\r\n\r\n0123456789");
    eventually("запись в журнале", || !r.stats.snapshot().log.is_empty());
    assert_eq!(r.stats.snapshot().log[0].up, seen.lock().unwrap().len() as u64);
}

/// C9: байты заголовков не в UTF-8 портились при пересылке.
#[test]
fn plain_http_header_bytes_are_forwarded_unchanged() {
    let _home = home();
    let (up, seen) = capture(0);
    save(vec![plain("a", up)]);
    let r = relay();
    r.request(b"GET http://example.test/ HTTP/1.1\r\nX-Name: caf\xe9 \xff\r\n\r\n");
    assert_eq!(*seen.lock().unwrap(), b"GET / HTTP/1.1\r\nX-Name: caf\xe9 \xff\r\nConnection: close\r\n\r\n");
}

/// C11: длины больше 255 переполняли байт и давали мусор вместо ошибки.
#[test]
fn socks5_lengths_over_255_are_refused_with_a_text() {
    let port = server(|mut c| {
        let head = read_exactly(&mut c, 2);
        let methods = read_exactly(&mut c, head[1] as usize);
        c.write_all(&[5, if methods.contains(&2) { 2 } else { 0 }]).unwrap();
        read_all(&mut c);
    });
    let rt = tokio::runtime::Runtime::new().unwrap();
    let error = |user: &str, pass: &str, target: &str| {
        let p = Proxy { scheme: "socks5".into(), host: "127.0.0.1".into(), port, user: user.into(), pass: pass.into() };
        rt.block_on(async { open_tunnel(&p, &Mutex::new(HashMap::new()), "id", target, Duration::from_secs(2)).await.err().unwrap() })
    };
    let long = "a".repeat(256);
    assert_eq!(error(&long, "p", "x.test:1"), "слишком длинный логин или пароль");
    assert_eq!(error("u", &long, "x.test:1"), "слишком длинный логин или пароль");
    assert_eq!(error("", "", &format!("{long}:1")), "слишком длинный адрес");
}

/// C13: после паники под блокировкой каждое следующее соединение тоже падало.
#[test]
fn a_poisoned_lock_does_not_break_later_connections() {
    let _home = home();
    save(vec![entry("v", VLESS)]);
    let r = relay();
    r.vless_ports.mark_failed("v");
    let ports = r.vless_ports.clone();
    let _ = std::thread::spawn(move || {
        let _g = ports.lock().unwrap();
        panic!("нарочно");
    })
    .join();
    assert!(r.request(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n").ends_with("VLESS ещё не запущен (sing-box не стартовал)"));
}

const VLESS: &str = "vless://bf000d23-0752-40b4-affe-68f7707a9661@127.0.0.1:1?type=tcp&security=none#v";

/// Было: пока sing-box ещё запускался, релей уходил на запасной прокси и сохранял этот выбор.
#[test]
fn starting_vless_is_waited_for_instead_of_switching_to_a_backup() {
    let _home = home();
    save(vec![entry("v", VLESS), plain("backup", echo_upstream())]);
    let r = relay();
    let (ports, socks) = (r.vless_ports.clone(), socks_upstream());
    let started = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        ports.lock().unwrap().insert("v".into(), socks);
    });
    assert_eq!(r.connect("x.test:1").1, OK_200);
    started.join().unwrap();
    assert_eq!(Config::load().unwrap().active, "v", "выбор пользователя не меняется");
    assert!(r.switched.lock().unwrap().is_empty());
}

/// Ждать стоит только запуска: если sing-box отказал, запасной прокси нужен сразу, и выбор сохраняется, как раньше.
#[test]
fn vless_that_failed_to_start_is_replaced_by_a_backup_at_once() {
    let _home = home();
    save(vec![entry("v", VLESS), plain("backup", echo_upstream())]);
    let r = relay();
    r.vless_ports.mark_failed("v");
    let t = std::time::Instant::now();
    assert_eq!(r.connect("x.test:1").1, OK_200);
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    assert_eq!(Config::load().unwrap().active, "backup");
    assert!(r.logs.lock().unwrap().contains(&"Прокси v: VLESS ещё не запущен (sing-box не стартовал), пробую запасной".to_string()));
}
