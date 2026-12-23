//! Поведение релея снаружи: CONNECT, обычный HTTP, локальные адреса, перечитывание настроек и запасные прокси.

mod relay_support;

use airoute_core::config::{config_path, Config};
use airoute_core::relay::{relay_alive, request_quit};
use airoute_core::route::{build_pac, Rules};
use relay_support::*;
use std::io::Write;
use std::net::Shutdown;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NOT_SAVED: &str = "Прокси ещё не сохранён";
const BAD_PASSWORD: &str = "Прокси не принял логин или пароль";
const BLOCKED: &str = "AIRoute отклонил адрес: телеметрия или реклама";

fn text_reply(status: &str, extra: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

#[test]
fn connect_replies_with_exact_200_and_pipes_both_directions() {
    let _home = home();
    save(vec![plain("a", echo_upstream())]);
    let r = relay();
    let (mut c, head) = r.connect("example.com:443");
    assert_eq!(head, OK_200);
    for msg in [&b"first"[..], b"second message"] {
        c.write_all(msg).unwrap();
        assert_eq!(read_exactly(&mut c, msg.len()), msg);
    }
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    let (mut tx, sent) = (c.try_clone().unwrap(), big.clone());
    let writer = std::thread::spawn(move || tx.write_all(&sent).unwrap());
    assert!(read_exactly(&mut c, big.len()) == big, "байты в туннеле исказились");
    writer.join().unwrap();
}

#[test]
fn connect_forwards_bytes_sent_together_with_the_request_head() {
    let _home = home();
    save(vec![plain("a", echo_upstream())]);
    let r = relay();
    let mut c = r.client();
    c.write_all(b"CONNECT example.com:443 HTTP/1.1\r\n\r\nearly-bytes").unwrap();
    assert_eq!(read_head(&mut c), OK_200);
    assert_eq!(read_exactly(&mut c, 11), b"early-bytes");
}

#[test]
fn connect_records_up_down_via_name_and_active_returns_to_zero() {
    let _home = home();
    save(vec![plain("a", echo_upstream())]);
    let r = relay();
    let mut c = r.client();
    c.write_all(b"CONNECT api.example.com:443 HTTP/1.1\r\n\r\nearly").unwrap();
    assert_eq!(read_head(&mut c), OK_200);
    assert_eq!(read_exactly(&mut c, 5), b"early");
    c.write_all(b"0123456").unwrap();
    assert_eq!(read_exactly(&mut c, 7), b"0123456");
    eventually("туннель открыт", || r.stats.snapshot().active == 1);
    c.shutdown(Shutdown::Write).unwrap();
    assert!(read_all(&mut c).is_empty());
    eventually("запись в журнале", || !r.stats.snapshot().log.is_empty());
    let s = r.stats.snapshot();
    assert_eq!(s.active, 0);
    let row = &s.log[0];
    assert_eq!((row.host.as_str(), row.via.as_str(), row.up, row.down), ("api.example.com:443", "Прокси a", 12, 12));
    assert_eq!(row.error, None);
    assert_eq!((s.total_up, s.total_down), (12, 12));
    assert_eq!((s.hosts[0].host.as_str(), s.hosts[0].conns, s.hosts[0].errors), ("example.com", 1, 0));
    assert!(r.logs.lock().unwrap().iter().all(|l| !l.contains("CONNECT")), "успех в журнал не пишется");
}

#[test]
fn connect_client_half_close_still_delivers_the_server_reply() {
    let _home = home();
    let up = server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let got = read_all(&mut c);
        std::thread::sleep(Duration::from_millis(100));
        c.write_all(format!("got {}", got.len()).as_bytes()).unwrap();
    });
    save(vec![plain("a", up)]);
    let r = relay();
    let (mut c, _) = r.connect("example.com:443");
    c.write_all(b"request").unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    assert_eq!(read_all(&mut c), b"got 7");
}

#[test]
fn connect_bad_password_answers_407_with_proxy_authenticate_and_russian_body() {
    let _home = home();
    let up = replying_upstream("HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n");
    save(vec![entry("a", &format!("127.0.0.1:{up}:u:p"))]);
    let r = relay();
    let reply = r.request(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n");
    assert_eq!(reply, text_reply("407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"upstream\"\r\n", BAD_PASSWORD));
    eventually("строка журнала", || r.logs.lock().unwrap().iter().any(|l| l == &format!("CONNECT example.com:443: {BAD_PASSWORD}")));
    let s = r.stats.snapshot();
    assert_eq!((s.log[0].error.as_deref(), s.log[0].via.as_str(), s.hosts[0].errors), (Some(BAD_PASSWORD), "", 1));
}

#[test]
fn connect_unreachable_upstream_answers_502_and_counts_a_host_error() {
    let _home = home();
    let dead = dead_port();
    save(vec![plain("a", dead)]);
    let r = relay();
    let reply = r.request(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n");
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 502 Bad Gateway\r\n") && !head.contains("Proxy-Authenticate"), "{head}");
    assert!(body.starts_with(&format!("нет связи с прокси 127.0.0.1:{dead}: ")), "{body}");
    let s = r.stats.snapshot();
    assert_eq!((s.log[0].up, s.log[0].down, s.hosts[0].conns, s.hosts[0].errors), (0, 0, 1, 1));
    assert_eq!(s.log[0].error.as_deref(), Some(body));
}

#[test]
fn connect_without_proxies_answers_502_proxy_not_saved() {
    let _home = home();
    let r = relay();
    assert_eq!(r.request(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n"), text_reply("502 Bad Gateway", "", NOT_SAVED));
}

/// Что увидел прокси: его CONNECT и то, что пришло в туннель.
type Seen = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

/// Прокси, за которым стоит «сайт»: запоминает всё присланное в туннель и отвечает «ok».
fn capturing_upstream(body_len: usize) -> (u16, Seen) {
    let seen: Seen = Default::default();
    let s = seen.clone();
    let port = server(move |mut c| {
        let connect = read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let mut head = vec![];
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if std::io::Read::read(&mut c, &mut b).unwrap_or(0) == 0 {
                return;
            }
            head.push(b[0]);
        }
        head.extend(read_exactly(&mut c, body_len));
        s.lock().unwrap().push((connect, head));
        c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
    });
    (port, seen)
}

#[test]
fn http_forward_rewrites_to_origin_form_strips_hop_headers_and_adds_connection_close() {
    let _home = home();
    let (up, seen) = capturing_upstream(4);
    save(vec![plain("a", up)]);
    let r = relay();
    let reply = r.request(
        b"POST http://example.test:81/p/a%20b?q=1&x HTTP/1.1\r\nHost: example.test:81\r\nProxy-Connection: keep-alive\r\n\
          connection: keep-alive\r\nKeep-Alive: timeout=5\r\nProxy-Authorization: Basic eDp5\r\nX-Other: v a l\r\nContent-Length: 4\r\n\r\nBODY",
    );
    assert_eq!(reply, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
    let seen = seen.lock().unwrap();
    assert!(seen[0].0.starts_with("CONNECT example.test:81 HTTP/1.1\r\n"), "{}", seen[0].0);
    assert_eq!(
        String::from_utf8_lossy(&seen[0].1),
        "POST /p/a%20b?q=1&x HTTP/1.1\r\nHost: example.test:81\r\nX-Other: v a l\r\nContent-Length: 4\r\nConnection: close\r\n\r\nBODY"
    );
}

#[test]
fn http_forward_counts_rewritten_head_in_upload_and_uses_default_port() {
    let _home = home();
    let (up, seen) = capturing_upstream(0);
    save(vec![plain("a", up)]);
    let r = relay();
    r.request(b"GET http://example.test/ HTTP/1.1\r\nHost: example.test\r\nProxy-Connection: close\r\n\r\n");
    eventually("запись в журнале", || !r.stats.snapshot().log.is_empty());
    let forwarded = "GET / HTTP/1.1\r\nHost: example.test\r\nConnection: close\r\n\r\n";
    assert_eq!(seen.lock().unwrap()[0].1, forwarded.as_bytes());
    let s = r.stats.snapshot();
    let row = &s.log[0];
    assert_eq!((row.host.as_str(), row.via.as_str(), row.up, row.down), ("example.test:80", "Прокси a", forwarded.len() as u64, 40));
}

#[test]
fn http_forward_failure_answers_502_without_a_log_line() {
    let _home = home();
    let r = relay();
    let reply = r.request(b"GET http://example.test/x HTTP/1.1\r\n\r\n");
    assert_eq!(reply, text_reply("502 Bad Gateway", "", NOT_SAVED));
    let s = r.stats.snapshot();
    assert_eq!((s.log[0].host.as_str(), s.log[0].error.as_deref()), ("example.test:80", Some(NOT_SAVED)));
    assert_eq!(r.logs.lock().unwrap().len(), 1, "только строка о запуске: {:?}", r.logs.lock().unwrap());
}

#[test]
fn local_endpoints_return_exact_status_and_headers() {
    let _home = home();
    let (quit, asked) = std::sync::mpsc::channel();
    let without_quit = relay();
    let r = relay_with(Some(quit));
    let health = |port, has| text_reply("200 OK", "", &format!("airoute ok port={port} proxy={has}\n"));
    assert_eq!(r.request(b"GET /health HTTP/1.1\r\n\r\n"), health(r.port, false));
    let c = save(vec![plain("a", 1)]);
    assert_eq!(r.request(b"GET /health?x=1 HTTP/1.1\r\n\r\n"), health(r.port, true));
    let pac = build_pac(&Rules::new(&c), r.port);
    let pac_reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{pac}",
        pac.len()
    );
    assert_eq!(r.request(b"GET /proxy.pac HTTP/1.1\r\n\r\n"), pac_reply);
    assert_eq!(r.request(b"GET /wpad.dat?v=2 HTTP/1.1\r\n\r\n"), pac_reply);
    let forbidden = text_reply("403 Forbidden", "", "forbidden");
    assert_eq!(r.request(b"GET /quit HTTP/1.1\r\nX-AIRoute-Token: tok\r\n\r\n"), forbidden);
    assert_eq!(r.request(b"POST /quit HTTP/1.1\r\nX-AIRoute-Token: bad\r\n\r\n"), forbidden);
    assert_eq!(r.request(b"POST /quit HTTP/1.1\r\n\r\n"), forbidden);
    assert_eq!(r.request(b"GET /other HTTP/1.1\r\n\r\n"), text_reply("404 Not Found", "", "AIRoute relay"));
    assert_eq!(without_quit.request(b"POST /quit HTTP/1.1\r\nx-airoute-token: tok\r\n\r\n"), text_reply("502 Bad Gateway", "", "shutdown unavailable").replace("502 Bad Gateway", "503 Bad Gateway"));
    assert!(asked.try_recv().is_err());
    assert_eq!(r.request(b"POST /quit HTTP/1.1\r\nx-airoute-token: tok\r\n\r\n"), text_reply("200 OK", "", "bye"));
    asked.recv_timeout(Duration::from_secs(3)).unwrap();
}

#[test]
fn relay_alive_and_request_quit_speak_the_same_wire_format_as_older_copies() {
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s = seen.clone();
    let port = server(move |mut c| {
        let head = read_head(&mut c);
        let body = if head.starts_with("POST") { "bye" } else { "airoute ok port=1 proxy=true\n" };
        s.lock().unwrap().push(head);
        c.write_all(text_reply("200 OK", "", body).as_bytes()).unwrap();
    });
    assert!(relay_alive(port));
    assert!(request_quit(port, "secret"));
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            "POST /quit HTTP/1.1\r\nHost: 127.0.0.1\r\nX-AIRoute-Token: secret\r\n\r\n",
        ]
    );
    let other = replying_upstream("HTTP/1.1 404 Not Found\r\n\r\nbye");
    assert!(!relay_alive(other) && !request_quit(other, "secret"));
    let dead = dead_port();
    assert!(!relay_alive(dead) && !relay_alive(0) && !request_quit(dead, "t") && !request_quit(0, "t") && !request_quit(port, ""));
}

#[test]
fn broken_request_heads_are_dropped_with_a_log_line() {
    let _home = home();
    let r = relay();
    let logged = |what: &str| eventually(what, || r.logs.lock().unwrap().iter().any(|l| l.starts_with(what)));
    let mut c = r.client();
    c.write_all(b"GET / HTTP/1.1\r\n").unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    assert!(read_all(&mut c).is_empty());
    logged("соединение закрыто");
    assert_eq!(r.request(b"BAD\x01 / HTTP/1.1\r\n\r\n"), "");
    logged("плохой запрос: ");
    let mut c = r.client();
    let line = format!("X-Long: {}\r\n", "a".repeat(1000));
    let _ = c.write_all(format!("GET / HTTP/1.1\r\n{}\r\n", line.repeat(70)).as_bytes());
    assert!(read_all(&mut c).is_empty());
    logged("слишком длинный заголовок");
}

#[test]
fn config_edit_is_used_by_the_next_connection_without_restart() {
    let _home = home();
    let one = server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\none").unwrap();
    });
    let two = server(|mut c| {
        read_head(&mut c);
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\ntwo").unwrap();
    });
    let mut cfg = save(vec![plain("1", one), plain("2", two)]);
    let r = relay();
    let through = |r: &Running| String::from_utf8(read_all(&mut r.connect("x.test:1").0)).unwrap();
    assert_eq!(through(&r), "one");
    cfg.active = "2".into();
    write(&cfg);
    assert_eq!(through(&r), "two");
}

#[test]
fn broken_config_file_keeps_the_last_good_config() {
    let _home = home();
    save(vec![plain("a", echo_upstream())]);
    let r = relay();
    assert_eq!(r.connect("x.test:1").1, OK_200);
    std::thread::sleep(Duration::from_millis(30));
    std::fs::write(config_path(), b"{ broken").unwrap();
    assert_eq!(r.connect("x.test:1").1, OK_200);
    assert!(r.request(b"GET /health HTTP/1.1\r\n\r\n").ends_with("proxy=true\n"));
}

#[test]
fn broken_config_file_without_a_good_one_means_no_proxies() {
    let _home = home();
    std::fs::create_dir_all(config_path().parent().unwrap()).unwrap();
    std::fs::write(config_path(), b"{ broken").unwrap();
    let r = relay();
    assert!(r.request(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n").ends_with(NOT_SAVED));
}

/// Прокси, который записывает своё имя и отказывает со своим кодом.
fn refusing(seen: &Lines, name: &'static str, code: u16) -> u16 {
    let seen = seen.clone();
    server(move |mut c| {
        read_head(&mut c);
        seen.lock().unwrap().push(name.into());
        let _ = c.write_all(format!("HTTP/1.1 {code} no-{name}\r\n\r\n").as_bytes());
    })
}

#[test]
fn failover_tries_active_then_list_order_and_returns_the_last_error() {
    let _home = home();
    let seen: Lines = Default::default();
    let (a, b, c) = (refusing(&seen, "a", 501), refusing(&seen, "b", 502), refusing(&seen, "c", 503));
    let mut cfg = save(vec![plain("a", a), plain("b", b), plain("c", c)]);
    cfg.active = "b".into();
    write(&cfg);
    let r = relay();
    let reply = r.request(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n");
    assert!(reply.ends_with("Прокси отказал: 503 no-c"), "{reply}");
    assert_eq!(*seen.lock().unwrap(), ["b", "a", "c"]);
    let logs = r.logs.lock().unwrap().clone();
    assert_eq!(logs.iter().filter(|l| l.contains("пробую запасной")).count(), 1);
    assert!(logs.contains(&"Прокси b: Прокси отказал: 502 no-b, пробую запасной".to_string()), "{logs:?}");
    assert_eq!(Config::load().unwrap().active, "b");
    assert!(r.switched.lock().unwrap().is_empty());
}

#[test]
fn failover_disabled_tries_only_the_active_proxy() {
    let _home = home();
    let seen: Lines = Default::default();
    let a = refusing(&seen, "a", 501);
    let mut cfg = save(vec![plain("a", a), plain("b", echo_upstream())]);
    cfg.failover = false;
    write(&cfg);
    let r = relay();
    assert!(r.request(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n").ends_with("Прокси отказал: 501 no-a"));
    assert!(!r.logs.lock().unwrap().iter().any(|l| l.contains("пробую запасной")));
}

#[test]
fn failover_success_saves_active_and_calls_on_switch_once() {
    let _home = home();
    save(vec![plain("dead", dead_port()), plain("good", echo_upstream())]);
    let r = relay();
    assert_eq!(r.connect("x.test:1").1, OK_200);
    assert_eq!(Config::load().unwrap().active, "good");
    assert_eq!(r.connect("x.test:1").1, OK_200);
    assert_eq!(*r.switched.lock().unwrap(), ["good"]);
    assert!(r.logs.lock().unwrap().contains(&"переключился на запасной прокси good".to_string()));
    eventually("обе записи", || r.stats.snapshot().log.len() == 2);
}

#[test]
fn vless_goes_through_the_local_socks_port_without_a_password() {
    let _home = home();
    let socks = socks_upstream();
    let link = "vless://bf000d23-0752-40b4-affe-68f7707a9661@vpn.example.com:443?security=tls#v";
    save(vec![entry("v", link)]);
    let r = relay();
    r.vless_ports.lock().unwrap().insert("v".into(), socks);
    let (mut c, head) = r.connect("x.test:1");
    assert_eq!(head, OK_200);
    c.write_all(b"through").unwrap();
    assert_eq!(read_exactly(&mut c, 7), b"through");
}

/// Сроки ожидания настоящие: 20 с на первый прокси и 12 с на запасной.
#[test]
#[ignore = "идёт 32 секунды, запуск с --include-ignored"]
fn silent_primary_is_abandoned_after_20s_and_backup_after_12s() {
    let _home = home();
    let silent = || server(|mut c| {
        read_head(&mut c);
        std::thread::sleep(Duration::from_secs(60));
    });
    save(vec![plain("a", silent()), plain("b", silent())]);
    let r = relay();
    let t = Instant::now();
    assert!(r.request(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n").ends_with("Прокси не ответил вовремя"));
    let secs = t.elapsed().as_secs_f64();
    assert!((31.9..36.0).contains(&secs), "{secs}");
}

#[test]
fn telemetry_and_ads_are_refused_without_touching_the_proxy() {
    let _home = home();
    let seen: Arc<Mutex<Vec<String>>> = Default::default();
    let s = seen.clone();
    let up = server(move |mut c| {
        s.lock().unwrap().push(read_head(&mut c));
        c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        echo(c);
    });
    let mut c = save(vec![plain("a", up), plain("b", up)]);
    let r = relay();
    let refused = text_reply("403 Forbidden", "", BLOCKED);
    // последний запрещён только в релее
    let targets = ["a.claude.ai:443", "A.Claude.AI.:443", "x.a.claude.ai:443", "bzr.openai.com:443", "http-intake.logs.us5.datadoghq.com:443"];
    for target in targets {
        assert_eq!(r.request(format!("CONNECT {target} HTTP/1.1\r\n\r\n").as_bytes()), refused, "{target}");
    }
    assert_eq!(r.request(b"GET http://A.Claude.ai./collect HTTP/1.1\r\n\r\n"), refused);
    // повторы не добавляют строк
    for target in targets {
        assert_eq!(r.request(format!("CONNECT {target} HTTP/1.1\r\n\r\n").as_bytes()), refused, "{target}");
    }
    // тело, досланное после заголовка, не превращает ответ в сброс соединения
    let mut post = r.client();
    post.write_all(b"POST http://a.claude.ai/collect HTTP/1.1\r\nContent-Length: 300000\r\n\r\n").unwrap();
    std::thread::sleep(Duration::from_millis(100));
    post.write_all(&vec![b'x'; 300_000]).unwrap();
    assert_eq!(String::from_utf8_lossy(&read_all(&mut post)), refused);
    drop(post);
    assert!(seen.lock().unwrap().is_empty(), "к прокси не обращались: {:?}", seen.lock().unwrap());
    assert_eq!(r.logs.lock().unwrap().len(), 1, "только строка о запуске: {:?}", r.logs.lock().unwrap());
    let s = r.stats.snapshot();
    assert_eq!(s.log.len(), targets.len() + 2);
    assert!(s.hosts.is_empty(), "в таблице сайтов отказов нет: {:?}", s.hosts);
    assert!(s.log.iter().all(|row| row.error.as_deref() == Some(BLOCKED) && row.via.is_empty() && row.up == 0));
    assert_eq!((s.log[0].host.as_str(), s.log.last().unwrap().host.as_str()), ("a.claude.ai:80", "a.claude.ai.:80"));
    let pac = r.request(b"GET /proxy.pac HTTP/1.1\r\n\r\n");
    assert!(pac.contains(r#""a.claude.ai":1"#) && !pac.contains("http-intake"), "{pac}");

    // соседние адреса идут как раньше: из списка и не из него
    for target in ["claude.ai:443", "xa.claude.ai:443", "example.com:443"] {
        assert_eq!(r.connect(target).1, OK_200, "{target}");
    }
    assert_eq!(seen.lock().unwrap().len(), 3);

    // свой адрес снимает запрет, выключенная группа забирает свои запреты: правила перечитываются вместе с файлом
    c.extra_domains = vec!["a.claude.ai".into()];
    write(&c);
    assert_eq!(r.connect("a.claude.ai:443").1, OK_200);
    assert_eq!(r.request(b"CONNECT bzr.openai.com:443 HTTP/1.1\r\n\r\n"), refused);
    c.groups.insert("openai".into(), false);
    write(&c);
    assert_eq!(r.connect("bzr.openai.com:443").1, OK_200);
}
