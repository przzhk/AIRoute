//! Разговор с вышестоящим прокси: HTTP CONNECT, SOCKS5 и TLS. Всё через open_tunnel.

mod relay_support;

use airoute_core::proxy::Proxy;
use airoute_core::relay::{open_tunnel, Stream};
use relay_support::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn proxy(scheme: &str, port: u16, user: &str, pass: &str) -> Proxy {
    Proxy { scheme: scheme.into(), host: "127.0.0.1".into(), port, user: user.into(), pass: pass.into() }
}

fn run<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Runtime::new().unwrap().block_on(f)
}

async fn open(p: &Proxy, target: &str) -> Result<Box<dyn Stream>, String> {
    open_tunnel(p, &Mutex::new(HashMap::new()), "id", target, Duration::from_secs(5)).await
}

fn error(p: &Proxy, target: &str) -> String {
    run(async { open(p, target).await.err().expect("туннель не должен открыться") })
}

/// Прокси, который запоминает запрос и отвечает частями.
fn scripted(parts: Vec<Vec<u8>>) -> (u16, Lines) {
    let seen: Lines = Default::default();
    let s = seen.clone();
    let port = server(move |mut c| {
        s.lock().unwrap().push(read_head(&mut c));
        for p in &parts {
            if c.write_all(p).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    (port, seen)
}

#[test]
fn connect_via_sends_exact_request_with_and_without_auth() {
    let (port, seen) = scripted(vec![b"HTTP/1.1 200 OK\r\n\r\n".to_vec()]);
    run(async {
        open(&proxy("http", port, "", ""), "api.example.com:443").await.unwrap();
        open(&proxy("http", port, "bob", "s3cret"), "api.example.com:443").await.unwrap();
    });
    let seen = seen.lock().unwrap();
    let head = "CONNECT api.example.com:443 HTTP/1.1\r\nHost: api.example.com:443\r\nUser-Agent: AIRoute/2.0\r\n";
    assert_eq!(seen[0], format!("{head}Proxy-Connection: Keep-Alive\r\n\r\n"));
    assert_eq!(seen[1], format!("{head}Proxy-Authorization: Basic Ym9iOnMzY3JldA==\r\nProxy-Connection: Keep-Alive\r\n\r\n"));
}

#[test]
fn connect_via_keeps_bytes_sent_right_after_the_response_head() {
    for parts in [
        vec![b"HTTP/1.1 200 OK\r\nServer: x\r\n\r\nhello".to_vec()],
        vec![b"HTTP/1.1 2".to_vec(), b"00 OK\r\n\r".to_vec(), b"\nhel".to_vec(), b"lo".to_vec()],
    ] {
        let (port, _) = scripted(parts);
        run(async {
            let mut s = open(&proxy("http", port, "", ""), "x.test:1").await.unwrap();
            let mut got = vec![];
            s.read_to_end(&mut got).await.unwrap();
            assert_eq!(got, b"hello");
        });
    }
}

#[test]
fn connect_via_keeps_leftover_and_still_writes_to_the_proxy() {
    let port = server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\nbanner|").unwrap();
        echo(c);
    });
    run(async {
        let mut s = open(&proxy("http", port, "", ""), "x.test:1").await.unwrap();
        s.write_all(b"ping").await.unwrap();
        s.flush().await.unwrap();
        let mut got = [0u8; 11];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, b"banner|ping");
    });
}

/// Заголовок ровно из `len` байт.
fn head_of(len: usize) -> Vec<u8> {
    let (start, end) = ("HTTP/1.1 200 OK\r\nX: ", "\r\n\r\n");
    format!("{start}{}{end}", "a".repeat(len - start.len() - end.len())).into_bytes()
}

#[test]
fn connect_via_maps_407_other_codes_eof_and_oversized_head_to_current_texts() {
    for (reply, want) in [
        (b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n".to_vec(), "Прокси не принял логин или пароль"),
        (b"HTTP/1.1 403 Forbidden by rule\r\n\r\n".to_vec(), "Прокси отказал: 403 Forbidden by rule"),
        (b"HTTP/1.0 502\r\n\r\n".to_vec(), "Прокси отказал: 502 "),
        (b"HTTP/1.1 200 OK\r\n".to_vec(), "Прокси закрыл соединение"),
        (vec![], "Прокси закрыл соединение"),
        (vec![b'a'; 20_000], "Прокси прислал странный ответ"),
        (head_of(16 * 1024 + 1), "Прокси прислал странный ответ"),
    ] {
        let (port, _) = scripted(vec![reply]);
        assert_eq!(error(&proxy("http", port, "", ""), "x.test:1"), want);
    }
    let (port, _) = scripted(vec![b"SSH-2.0-OpenSSH\r\n\r\n".to_vec()]);
    let e = error(&proxy("http", port, "", ""), "x.test:1");
    assert!(e.starts_with("Прокси не ответил: "), "{e}");
    // ровно 16 КиБ — ещё допустимо
    let (port, _) = scripted(vec![head_of(16 * 1024)]);
    run(async { open(&proxy("http", port, "", ""), "x.test:1").await.unwrap() });
}

#[test]
fn unknown_scheme_in_an_old_config_behaves_as_http() {
    let (port, seen) = scripted(vec![b"HTTP/1.1 200 OK\r\n\r\n".to_vec()]);
    run(async { open(&proxy("HTTPS", port, "", ""), "x.test:1").await.unwrap() });
    assert!(seen.lock().unwrap()[0].starts_with("CONNECT x.test:1 "));
}

#[test]
fn timeout_and_unreachable_proxy_texts() {
    let silent = server(|mut c| {
        read_head(&mut c);
        std::thread::sleep(Duration::from_secs(5));
    });
    for scheme in ["http", "socks5"] {
        let e = run(async {
            let p = proxy(scheme, silent, "", "");
            open_tunnel(&p, &Mutex::new(HashMap::new()), "id", "x.test:1", Duration::from_millis(200)).await.err().unwrap()
        });
        assert_eq!(e, "Прокси не ответил вовремя");
        let dead = dead_port();
        let e = error(&proxy(scheme, dead, "", ""), "x.test:1");
        assert!(e.starts_with(&format!("нет связи с прокси 127.0.0.1:{dead}: ")), "{e}");
    }
}

#[derive(Default)]
struct Socks {
    greeting: Vec<u8>,
    auth: Vec<u8>,
    request: Vec<u8>,
}

/// SOCKS5-сервер по сценарию: `method` в ответ на приветствие, `status` на пароль, затем `reply` на запрос.
fn socks(method: [u8; 2], status: u8, reply: Vec<u8>) -> (u16, Arc<Mutex<Socks>>) {
    let seen: Arc<Mutex<Socks>> = Default::default();
    let s = seen.clone();
    let port = server(move |mut c| {
        let mut greeting = read_exactly(&mut c, 2);
        greeting.extend(read_exactly(&mut c, greeting[1] as usize));
        s.lock().unwrap().greeting = greeting;
        c.write_all(&method).unwrap();
        if method[0] != 5 {
            return;
        }
        if method[1] == 2 {
            let mut auth = read_exactly(&mut c, 2);
            auth.extend(read_exactly(&mut c, auth[1] as usize));
            let pl = read_exactly(&mut c, 1);
            auth.push(pl[0]);
            auth.extend(read_exactly(&mut c, pl[0] as usize));
            s.lock().unwrap().auth = auth;
            c.write_all(&[1, status]).unwrap();
            if status != 0 {
                return;
            }
        } else if method[1] != 0 {
            return;
        }
        read_request(&mut c, &s);
        let _ = c.write_all(&reply);
        let _ = c.shutdown(std::net::Shutdown::Write);
        let _ = c.read(&mut [0u8; 1]);
    });
    (port, seen)
}

fn read_request(c: &mut TcpStream, s: &Mutex<Socks>) {
    let mut req = read_exactly(c, 4);
    let n = match req[3] {
        1 => 4,
        4 => 16,
        _ => {
            req.push(read_exactly(c, 1)[0]);
            req[4] as usize
        }
    };
    req.extend(read_exactly(c, n + 2));
    s.lock().unwrap().request = req;
}

const GRANTED: [u8; 10] = [5, 0, 0, 1, 0, 0, 0, 0, 0, 0];

#[test]
fn socks5_request_bytes_for_domain_ipv4_and_bracketed_ipv6() {
    let mut domain = vec![5, 1, 0, 3, 11];
    domain.extend_from_slice(b"example.com");
    domain.extend_from_slice(&443u16.to_be_bytes());
    let ipv4 = vec![5, 1, 0, 1, 10, 1, 2, 3, 0, 80];
    let mut ipv6 = vec![5, 1, 0, 4];
    ipv6.extend_from_slice(&"2001:db8::1".parse::<std::net::Ipv6Addr>().unwrap().octets());
    ipv6.extend_from_slice(&8443u16.to_be_bytes());
    for (target, want) in [("example.com:443", domain), ("10.1.2.3:80", ipv4), ("[2001:db8::1]:8443", ipv6)] {
        let (port, seen) = socks([5, 0], 0, GRANTED.to_vec());
        run(async { open(&proxy("socks5", port, "", ""), target).await.unwrap() });
        let seen = seen.lock().unwrap();
        assert_eq!(seen.greeting, [5, 1, 0]);
        assert_eq!(seen.request, want, "{target}");
    }
    let (port, seen) = socks([5, 2], 0, GRANTED.to_vec());
    run(async { open(&proxy("socks5", port, "alice", "pw"), "example.com:443").await.unwrap() });
    let seen = seen.lock().unwrap();
    assert_eq!(seen.greeting, [5, 2, 0, 2]);
    assert_eq!(seen.auth, b"\x01\x05alice\x02pw");
}

#[test]
fn socks5_reply_address_of_any_type_is_consumed_and_data_follows() {
    let replies: [&[u8]; 3] = [
        &[5, 0, 0, 1, 1, 2, 3, 4, 0, 80],
        &[5, 0, 0, 3, 2, b'h', b'i', 0, 80],
        &[5, 0, 0, 4, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 0, 80],
    ];
    for reply in replies {
        let (port, _) = socks([5, 0], 0, [reply, b"data"].concat());
        run(async {
            let mut s = open(&proxy("socks5", port, "", ""), "x.test:1").await.unwrap();
            let mut got = [0u8; 4];
            s.read_exact(&mut got).await.unwrap();
            assert_eq!(&got, b"data");
        });
    }
}

#[test]
fn socks5_reply_codes_and_auth_failures_map_to_current_texts() {
    let refused = |code| vec![5, code, 0, 1, 0, 0, 0, 0, 0, 0];
    for (method, status, user, reply, want) in [
        ([4, 0], 0, "", GRANTED.to_vec(), "это не SOCKS5-прокси"),
        ([5, 0xff], 0, "", GRANTED.to_vec(), "Прокси требует логин и пароль"),
        ([5, 0xff], 0, "u", GRANTED.to_vec(), "Прокси не принял логин или пароль"),
        ([5, 1], 0, "u", GRANTED.to_vec(), "Прокси не принял логин или пароль"),
        ([5, 2], 1, "u", GRANTED.to_vec(), "Прокси не принял логин или пароль"),
        ([5, 0], 0, "", refused(2), "Прокси отказал: запрещено правилами прокси"),
        ([5, 0], 0, "", refused(3), "Прокси отказал: сеть недоступна"),
        ([5, 0], 0, "", refused(4), "Прокси отказал: сайт недоступен"),
        ([5, 0], 0, "", refused(5), "Прокси отказал: соединение отклонено"),
        ([5, 0], 0, "", refused(1), "Прокси отказал: ошибка"),
    ] {
        let (port, _) = socks(method, status, reply);
        assert_eq!(error(&proxy("socks5", port, user, "p"), "x.test:1"), want);
    }
    let (port, _) = socks([5, 0], 0, GRANTED.to_vec());
    assert_eq!(error(&proxy("socks5", port, "", ""), "no-port"), "плохой адрес");
    assert_eq!(error(&proxy("socks5", port, "", ""), "host:99999"), "плохой порт");
    let (port, _) = socks([5, 0], 0, vec![]);
    let e = error(&proxy("socks5", port, "", ""), "x.test:1");
    assert!(e.starts_with("Прокси не ответил: "), "{e}");
}

/// Настоящий TLS проверить нечем (корни зашиты), зато виден текст ошибки с адресом.
#[test]
fn https_scheme_against_a_plain_server_reports_tls_error_with_address() {
    let port = server(|mut c| {
        let _ = c.read(&mut [0u8; 512]);
        let _ = c.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n");
    });
    let e = error(&proxy("https", port, "", ""), "x.test:1");
    assert!(e.starts_with(&format!("нет связи с прокси 127.0.0.1:{port} (TLS): ")), "{e}");
}
