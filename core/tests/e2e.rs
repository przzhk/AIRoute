use airoute_core::config::{Config, ProxyEntry};
use airoute_core::proxy::parse_proxy;
use airoute_core::relay::{pick_port, relay_alive, Relay};
use base64::Engine;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;

/// HTTP-прокси с логином bob:s3cret (CONNECT).
fn http_upstream() -> u16 {
    let ln = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ln.local_addr().unwrap().port();
    let want = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("bob:s3cret"));
    thread::spawn(move || {
        for c in ln.incoming().flatten() {
            let want = want.clone();
            thread::spawn(move || {
                let mut c = c;
                let mut head = vec![];
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if c.read(&mut b).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(b[0]);
                }
                let h = String::from_utf8_lossy(&head).to_string();
                if !h.contains(&want) {
                    let _ = c.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n");
                    return;
                }
                let target = h.split_whitespace().nth(1).unwrap().to_string();
                let up = TcpStream::connect(&target).unwrap();
                c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                pipe(c, up);
            });
        }
    });
    port
}

/// SOCKS5 с логином alice:pw.
fn socks_upstream() -> u16 {
    let ln = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ln.local_addr().unwrap().port();
    thread::spawn(move || {
        for c in ln.incoming().flatten() {
            thread::spawn(move || {
                let mut c = c;
                let mut b = [0u8; 2];
                c.read_exact(&mut b).unwrap();
                let mut m = vec![0u8; b[1] as usize];
                c.read_exact(&mut m).unwrap();
                c.write_all(&[5, 2]).unwrap();
                let mut v = [0u8; 2];
                c.read_exact(&mut v).unwrap();
                let mut u = vec![0u8; v[1] as usize];
                c.read_exact(&mut u).unwrap();
                let mut pl = [0u8; 1];
                c.read_exact(&mut pl).unwrap();
                let mut p = vec![0u8; pl[0] as usize];
                c.read_exact(&mut p).unwrap();
                if u != b"alice" || p != b"pw" {
                    c.write_all(&[1, 1]).unwrap();
                    return;
                }
                c.write_all(&[1, 0]).unwrap();
                let mut h = [0u8; 4];
                c.read_exact(&mut h).unwrap();
                let host = match h[3] {
                    1 => {
                        let mut a = [0u8; 4];
                        c.read_exact(&mut a).unwrap();
                        format!("{}.{}.{}.{}", a[0], a[1], a[2], a[3])
                    }
                    3 => {
                        let mut l = [0u8; 1];
                        c.read_exact(&mut l).unwrap();
                        let mut d = vec![0u8; l[0] as usize];
                        c.read_exact(&mut d).unwrap();
                        String::from_utf8(d).unwrap()
                    }
                    _ => return,
                };
                let mut pb = [0u8; 2];
                c.read_exact(&mut pb).unwrap();
                let up = TcpStream::connect((host.as_str(), u16::from_be_bytes(pb))).unwrap();
                c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                pipe(c, up);
            });
        }
    });
    port
}

fn pipe(a: TcpStream, b: TcpStream) {
    let (mut a2, mut b2) = (a.try_clone().unwrap(), b.try_clone().unwrap());
    let (mut a, mut b) = (a, b);
    thread::spawn(move || {
        let _ = std::io::copy(&mut a2, &mut b2);
        let _ = b2.shutdown(std::net::Shutdown::Write);
    });
    let _ = std::io::copy(&mut b, &mut a);
}

fn target_server() -> u16 {
    let ln = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = ln.local_addr().unwrap().port();
    thread::spawn(move || {
        for c in ln.incoming().flatten() {
            thread::spawn(move || {
                let mut c = c;
                let mut buf = [0u8; 4096];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("?").to_string();
                let body = format!("hello {path}");
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            });
        }
    });
    port
}

fn get_via(relay_port: u16, url: &str) -> Result<String, String> {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let cl = reqwest::Client::builder().proxy(reqwest::Proxy::all(format!("http://127.0.0.1:{relay_port}")).unwrap()).build().unwrap();
        let r = cl.get(url).send().await.map_err(|e| e.to_string())?;
        let code = r.status().as_u16();
        let t = r.text().await.map_err(|e| e.to_string())?;
        if code != 200 {
            return Err(format!("{code}: {t}"));
        }
        Ok(t)
    })
}

static PROFILE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn everything() {
    let _profile = PROFILE.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("AIROUTE_HOME", dir.path());
    let http = http_upstream();
    let socks = socks_upstream();
    let target = target_server();
    let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(); // никто не слушает

    let mut c = Config::default();
    c.proxies = vec![
        ProxyEntry { id: "dead".into(), name: "Мёртвый".into(), proxy: parse_proxy(&format!("127.0.0.1:{dead}:x:y")).unwrap() },
        ProxyEntry { id: "http".into(), name: "HTTP".into(), proxy: parse_proxy(&format!("127.0.0.1:{http}:bob:s3cret")).unwrap() },
        ProxyEntry { id: "socks".into(), name: "SOCKS".into(), proxy: parse_proxy(&format!("socks5://alice:pw@127.0.0.1:{socks}")).unwrap() },
    ];
    c.active = "http".into();
    c.token = "tok".into();
    c.save().unwrap();

    // relay в отдельном runtime
    let switched = Arc::new(std::sync::Mutex::new(vec![]));
    let sw = switched.clone();
    let (quit, stopped) = std::sync::mpsc::channel();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let (ln, port) = pick_port(0).await.unwrap();
            let mut r = Relay::new(port, Arc::new(|s| eprintln!("relay: {s}")));
            r.on_quit = Some(Arc::new(move || quit.send(()).unwrap()));
        r.on_switch = Some(Arc::new(move |id| sw.lock().unwrap().push(id)));
            tx.send((port, r.stats.clone())).unwrap();
            r.serve(ln).await;
        });
    });
    let (rport, stats) = rx.recv().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(relay_alive(rport));

    // 1. HTTP-прокси с паролем: обычный HTTP через туннель
    assert_eq!(get_via(rport, &format!("http://127.0.0.1:{target}/a?b=1")).unwrap(), "hello /a?b=1");

    // 2. SOCKS5
    let mut c2 = Config::load().unwrap();
    assert_eq!(c2.proxies[1].proxy.pass, "s3cret");
    c2.active = "socks".into();
    c2.save().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(get_via(rport, &format!("http://localhost:{target}/socks")).unwrap(), "hello /socks");

    // 3. запасной: активный мёртвый -> релей сам переходит на следующий
    let mut c3 = Config::load().unwrap();
    c3.active = "dead".into();
    c3.save().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(get_via(rport, &format!("http://127.0.0.1:{target}/fo")).unwrap(), "hello /fo");
    assert_eq!(switched.lock().unwrap().as_slice(), &["http".to_string()]);
    assert_eq!(Config::load().unwrap().active, "http");

    // 4. неверный пароль без запасных — понятная ошибка
    let mut c4 = Config::load().unwrap();
    c4.proxies.retain(|e| e.id == "http");
    c4.proxies[0].proxy.pass = "wrong".into();
    c4.save().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let e = get_via(rport, &format!("http://127.0.0.1:{target}/x")).unwrap_err();
    assert!(e.contains("407") && e.contains("логин"), "{e}");

    // 5. PAC и статистика
    let pac = get_plain(rport, "/proxy.pac");
    assert!(pac.contains("\"claude.ai\"") && pac.contains(&format!("PROXY 127.0.0.1:{rport}; DIRECT")));
    let snap = stats.snapshot();
    assert!(snap.log.len() >= 4, "{}", snap.log.len());
    assert!(snap.hosts.iter().any(|h| h.host == "127.0.0.1" && h.down > 0));

    // 6. остановка по токену
    let mut s = TcpStream::connect(("127.0.0.1", rport)).unwrap();
    s.write_all(b"POST /quit HTTP/1.1\r\nHost: x\r\nX-AIRoute-Token: bad\r\n\r\n").unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    assert!(out.contains("403"));
    assert!(stopped.try_recv().is_err());
    let mut client = TcpStream::connect(("127.0.0.1", rport)).unwrap();
    client.write_all(b"POST /quit HTTP/1.1\r\nHost: x\r\nX-AIRoute-Token: tok\r\n\r\n").unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    assert!(response.contains("bye"));
    stopped.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
}

fn get_plain(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn integrations() {
    let _profile = PROFILE.lock().unwrap();
    use airoute_core::integrations::*;
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("AIROUTE_HOME", dir.path());
    std::env::set_var("USERPROFILE", dir.path());
    std::env::set_var("APPDATA", dir.path());
    let p = claude_settings_path();
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, r#"{"model":"opus","env":{"FOO":"1"}}"#).unwrap();
    set_claude_code(true, 18765).unwrap();
    let s = std::fs::read_to_string(&p).unwrap();
    assert!(s.contains("\"HTTPS_PROXY\": \"http://127.0.0.1:18765\"") && s.contains("\"FOO\": \"1\"") && s.contains("opus"), "{s}");
    set_claude_code(false, 18765).unwrap();
    let s = std::fs::read_to_string(&p).unwrap();
    assert!(!s.contains("PROXY") && s.contains("FOO"), "{s}");

    let a = antigravity_settings_path();
    std::fs::create_dir_all(a.parent().unwrap()).unwrap();
    std::fs::write(&a, "{\n // c\n \"editor.fontSize\": 14, /* x */\n \"url\": \"http://a//b\",\n}\n").unwrap();
    set_antigravity(true, 18800).unwrap();
    let s = std::fs::read_to_string(&a).unwrap();
    assert!(s.contains("\"http.proxy\": \"http://127.0.0.1:18800\"") && s.contains("http://a//b"), "{s}");
    set_antigravity(false, 18800).unwrap();
    assert!(!std::fs::read_to_string(&a).unwrap().contains("http.proxy"));

    let npm = dir.path().join("npm");
    std::fs::create_dir_all(&npm).unwrap();
    std::fs::write(npm.join("codex.cmd"), "@echo real").unwrap();
    assert!(write_codex_wrapper(18777).unwrap().is_some());
    let w = std::fs::read(codex_wrapper_dir().join("codex.cmd")).unwrap();
    let (w, _, _) = encoding_rs::IBM866.decode(&w);
    assert!(w.contains("set \"HTTPS_PROXY=http://127.0.0.1:18777\"") && w.contains("%*") && w.contains("Создана AIRoute"), "{w}");
    // Не трогаем пользовательский PATH даже на Windows.
    let local_path = path_with("test-bin", &codex_wrapper_dir(), true);
    assert_eq!(path_with(&local_path, &codex_wrapper_dir(), false), "test-bin");
}

/// VLESS через настоящий sing-box (локальный сервер vless без TLS). Нужен SINGBOX=путь.
#[test]
#[ignore = "requires SINGBOX, run with --include-ignored"]
fn vless_singbox() {
    let bin = std::env::var("SINGBOX").expect("SINGBOX не задан");
    let dir = tempfile::tempdir().unwrap();
    let target = target_server();
    let srv_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let uuid = "bf000d23-0752-40b4-affe-68f7707a9661";
    let srv = serde_json::json!({"log":{"level":"warn"},"inbounds":[{"type":"vless","listen":"127.0.0.1","listen_port":srv_port,"users":[{"uuid":uuid}]}],"outbounds":[{"type":"direct"}]});
    let sp = dir.path().join("srv.json");
    std::fs::write(&sp, srv.to_string()).unwrap();
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let _server = Server(std::process::Command::new(&bin).args(["run", "-c"]).arg(&sp).spawn().unwrap());
    std::thread::sleep(std::time::Duration::from_millis(500));

    let link = format!("vless://{uuid}@127.0.0.1:{srv_port}?type=tcp&security=none#test");
    let entry = ProxyEntry { id: "0a0b0c0d0e0f".into(), name: "VLESS".into(), proxy: parse_proxy(&link).unwrap() };
    let sb = airoute_core::singbox::SingBox::with_dir(Some(bin.into()), dir.path().join("sb"));
    let ports: Arc<std::sync::Mutex<std::collections::HashMap<String, u16>>> = Default::default();
    // свой каталог настроек, чтобы не мешать другим тестам: sing-box пишет в app_dir
    let errs = sb.sync(std::slice::from_ref(&entry), &ports);
    assert!(errs.is_empty(), "{errs:?}");
    let local = sb.wait_ready("0a0b0c0d0e0f", &ports, std::time::Duration::from_secs(10)).expect("sing-box не запустился");
    let rt = tokio::runtime::Runtime::new().unwrap();
    // Два реальных туннеля через один sing-box до и после замены релея.
    let replacement = Relay::new(0, Arc::new(|_| {}));
    for current in [&ports, &replacement.vless_ports] {
        assert!(sb.sync(std::slice::from_ref(&entry), current).is_empty());
        assert_eq!(current.lock().unwrap().get(&entry.id), Some(&local));
        let body = rt.block_on(async {
            let mut s = airoute_core::relay::open_tunnel(&entry.proxy, current, "0a0b0c0d0e0f", &format!("127.0.0.1:{target}"), std::time::Duration::from_secs(5)).await.unwrap();
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            s.write_all(b"GET /vless HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            out
        });
        assert!(body.contains("hello /vless"), "{body}");
    }
    assert!(ports.lock().unwrap().is_empty());
    sb.stop_all();
}
