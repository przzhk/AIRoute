//! Жизненный цикл sing-box (P2-02, P3-01): готовность, повтор при занятом порте,
//! ранний выход, удаление временных файлов, настоящие соединения по ссылкам с местным сервером.
//! Нужен настоящий sing-box: переменная SINGBOX
//! или src-tauri/binaries/sing-box-x86_64-unknown-linux-gnu.

use airoute_core::config::ProxyEntry;
use airoute_core::proxy::{parse_link, parse_proxy};
use airoute_core::relay::open_tunnel;
use airoute_core::singbox::{config, LogFn, Ports, SingBox};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn bin() -> Option<PathBuf> {
    if let Ok(b) = std::env::var("SINGBOX") {
        return Some(b.into());
    }
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src-tauri/binaries/sing-box-x86_64-unknown-linux-gnu");
    p.is_file().then_some(p)
}

fn vless(id: &str, port: u16) -> ProxyEntry {
    let link = format!("vless://bf000d23-0752-40b4-affe-68f7707a9661@127.0.0.1:{port}?type=tcp&security=none#t");
    ProxyEntry { id: id.into(), name: format!("VLESS {id}"), proxy: parse_proxy(&link).unwrap() }
}

fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default();
    v.sort();
    v
}

type Lines = Arc<Mutex<Vec<String>>>;

fn logs() -> (Lines, LogFn) {
    let l: Arc<Mutex<Vec<String>>> = Default::default();
    let l2 = l.clone();
    (l, Arc::new(move |s| l2.lock().unwrap().push(s)))
}

#[test]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
fn start_ready_remove_and_no_config_left() {
    let bin = bin().expect("укажите путь к sing-box в SINGBOX");
    let d = tempfile::tempdir().unwrap();
    let sb = SingBox::with_dir(Some(bin), d.path().to_path_buf());
    let (lg, f) = logs();
    sb.set_log(f);
    let ports: Ports = Default::default();
    // два VLESS одновременно
    let a = vless("0000000000aa", 1);
    let b = vless("0000000000bb", 2);
    assert!(sb.sync(&[a.clone(), b.clone()], &ports).is_empty());
    let pa = sb.wait_ready("0000000000aa", &ports, Duration::from_secs(15)).expect("a не готов");
    let pb = sb.wait_ready("0000000000bb", &ports, Duration::from_secs(15)).expect("b не готов");
    assert_ne!(pa, pb);
    let previous = ports;
    let ports: Ports = Default::default();
    assert!(sb.sync(&[a.clone(), b.clone()], &ports).is_empty());
    assert!(previous.lock().unwrap().is_empty());
    assert_eq!(ports.lock().unwrap().get(&a.id), Some(&pa));
    assert_eq!(ports.lock().unwrap().get(&b.id), Some(&pb));
    assert!(!files(d.path()).iter().any(|f| f.ends_with(".json")), "конфигурации с UUID удалены после запуска: {:?}", files(d.path()));
    let text = lg.lock().unwrap().join("\n");
    assert!(!text.contains("bf000d23"), "в журнале нет UUID: {text}");
    // правка ссылки — старый процесс останавливается, новый запускается
    let mut b2 = b.clone();
    b2.proxy = parse_proxy("vless://aaaaaaaa-0752-40b4-affe-68f7707a9661@127.0.0.1:3?type=tcp&security=none#t").unwrap();
    assert!(sb.sync(&[a.clone(), b2], &ports).is_empty());
    let pb2 = sb.wait_ready("0000000000bb", &ports, Duration::from_secs(15)).expect("b после правки");
    assert!(pb2 > 0);
    // удаление одного прокси — его порт и файлы исчезают
    sb.sync(std::slice::from_ref(&a), &ports);
    assert!(!ports.lock().unwrap().contains_key("0000000000bb"));
    assert!(!files(d.path()).iter().any(|f| f.starts_with("0000000000bb")));
    assert_eq!(sb.running(), 1);
    sb.stop_all();
    assert!(files(d.path()).is_empty(), "после выхода каталог пуст: {:?}", files(d.path()));
}

#[test]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
fn port_conflict_is_retried_with_new_port() {
    let bin = bin().expect("укажите путь к sing-box в SINGBOX");
    let d = tempfile::tempdir().unwrap();
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = busy.local_addr().unwrap().port();
    let sb = SingBox::with_dir(Some(bin), d.path().to_path_buf());
    let (lg, f) = logs();
    sb.set_log(f);
    let mut first = true;
    sb.set_port_picker(move || {
        if first {
            first = false;
            return Ok(busy_port);
        }
        Ok(TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port())
    });
    let ports: Ports = Default::default();
    sb.sync(&[vless("0000000000cc", 1)], &ports);
    let p = sb.wait_ready("0000000000cc", &ports, Duration::from_secs(20)).expect("после повтора sing-box должен работать");
    assert_ne!(p, busy_port);
    assert!(lg.lock().unwrap().iter().any(|s| s.contains("порт занят")), "{:?}", lg.lock().unwrap());
    sb.stop_all();
    drop(busy);
}

#[test]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
fn attempts_exhausted_gives_clear_error() {
    let bin = bin().expect("укажите путь к sing-box в SINGBOX");
    let d = tempfile::tempdir().unwrap();
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let busy_port = busy.local_addr().unwrap().port();
    let sb = SingBox::with_dir(Some(bin), d.path().to_path_buf());
    let (lg, f) = logs();
    sb.set_log(f);
    sb.set_port_picker(move || Ok(busy_port));
    let ports: Ports = Default::default();
    sb.sync(&[vless("0000000000dd", 1)], &ports);
    assert_eq!(sb.wait_ready("0000000000dd", &ports, Duration::from_secs(30)), None);
    assert!(ports.lock().unwrap().is_empty(), "неготовый порт не попал в карту");
    assert_eq!(sb.running(), 0, "неуспешный процесс не считается работающим");
    assert!(files(d.path()).is_empty(), "временные файлы удалены: {:?}", files(d.path()));
    let text = lg.lock().unwrap().join("\n");
    assert!(text.contains("не запустился"), "{text}");
    drop(busy);
}

#[test]
fn early_exit_is_not_running() {
    // «sing-box», который сразу завершается
    let d = tempfile::tempdir().unwrap();
    let fake = if cfg!(windows) { PathBuf::from("cmd.exe") } else { PathBuf::from(if cfg!(target_os = "macos") { "/usr/bin/false" } else { "/bin/false" }) };
    assert!(cfg!(windows) || fake.exists());
    let sb = SingBox::with_dir(Some(fake), d.path().join("sb"));
    let (lg, f) = logs();
    sb.set_log(f);
    let ports: Ports = Default::default();
    sb.sync(&[vless("0000000000ee", 1)], &ports);
    assert_eq!(sb.wait_ready("0000000000ee", &ports, Duration::from_secs(10)), None);
    assert_eq!(sb.running(), 0);
    assert!(files(&d.path().join("sb")).is_empty());
    assert!(lg.lock().unwrap().iter().any(|s| s.contains("не запустился")));
}

/// Было: sing-box объяснял отказ в stderr, а в журнале оставалось только «процесс завершился».
#[test]
fn the_refusal_of_sing_box_reaches_the_log() {
    let d = tempfile::tempdir().unwrap();
    let fake = d.path().join(if cfg!(windows) { "fake.cmd" } else { "fake.sh" });
    let script = if cfg!(windows) {
        "@echo FATAL[0000] initialize outbound[0]: fake refusal 1>&2\r\n@exit /b 1\r\n"
    } else {
        "#!/bin/sh\necho 'FATAL[0000] initialize outbound[0]: fake refusal' >&2\nexit 1\n"
    };
    std::fs::write(&fake, script).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let sb = SingBox::with_dir(Some(fake), d.path().join("sb"));
    let (lg, f) = logs();
    sb.set_log(f);
    let ports: Ports = Default::default();
    sb.sync(&[vless("0000000000ad", 1)], &ports);
    assert_eq!(sb.wait_ready("0000000000ad", &ports, Duration::from_secs(10)), None);
    let text = lg.lock().unwrap().join("\n");
    assert!(text.contains("не запустился: sing-box отказал: initialize outbound[0]: fake refusal"), "{text}");
}

#[test]
fn missing_binary_reports_immediately() {
    let d = tempfile::tempdir().unwrap();
    let sb = SingBox::with_dir(None, d.path().to_path_buf());
    let errs = sb.sync(&[vless("0000000000ff", 1)], &Default::default());
    assert!(errs.iter().any(|e| e.contains("не найден")), "{errs:?}");
}

#[test]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
fn rapid_edits_and_relay_restart_during_start() {
    let d = tempfile::tempdir().unwrap();
    let sb = SingBox::with_dir(Some(bin().expect("SINGBOX")), d.path().to_path_buf());
    let old: Ports = Default::default();
    let new: Ports = Default::default();
    let id = "0000000000af";
    for port in 1..=5 {
        sb.sync(&[vless(id, port)], &old);
    }
    sb.sync(&[vless(id, 5)], &new);
    sb.wait_ready(id, &new, Duration::from_secs(15)).expect("последний запуск");
    assert!(old.lock().unwrap().is_empty());
    assert_eq!(sb.running(), 1);
    sb.stop_all();
    assert!(new.lock().unwrap().is_empty());
    assert!(files(d.path()).is_empty());
}

/// Релей ждёт запуска sing-box, поэтому об отказе он должен узнать: иначе каждое соединение стояло бы весь срок.
#[test]
fn failed_start_is_reported_to_the_relay() {
    use airoute_core::config::Config;
    use airoute_core::relay::Relay;
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("AIROUTE_HOME", d.path());
    let e = vless("0000000000aa", 1);
    Config { active: e.id.clone(), proxies: vec![e.clone()], ..Config::default() }.save().unwrap();
    for bin in [None, Some(d.path().join("нет такого файла.exe"))] {
        let r = Relay::new(0, Arc::new(|_| {}));
        let sb = SingBox::with_dir(bin, d.path().join("sb"));
        sb.sync(std::slice::from_ref(&e), &r.singbox_ports);
        let t = std::time::Instant::now();
        let reply = tokio::runtime::Runtime::new().unwrap().block_on(async {
            let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = ln.local_addr().unwrap().port();
            tokio::spawn(r.serve(ln));
            let mut client = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            client.write_all(b"CONNECT x.test:1 HTTP/1.1\r\n\r\n").await.unwrap();
            let mut reply = String::new();
            client.read_to_string(&mut reply).await.unwrap();
            reply
        });
        assert!(reply.ends_with("Прокси ещё не запущен (sing-box не стартовал)"), "{reply}");
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    }
}

// Соединения по ссылкам: сервер sing-box и наш клиент, всё на 127.0.0.1.

const NEEDS_BIN: &str = "нужна переменная SINGBOX с настоящим sing-box";
const UUID: &str = "bf000d23-0752-40b4-affe-68f7707a9661";

fn sing_box(args: &[&str], stdin: &[u8]) -> std::process::Output {
    let mut child = Command::new(bin().expect(NEEDS_BIN))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

fn generate(args: &[&str]) -> String {
    String::from_utf8(sing_box(&[&["generate"], args].concat(), b"").stdout).unwrap()
}

/// SHA-256 открытого ключа сертификата: то, что сверяется по pinSHA256.
fn key_pin(pem: &str) -> String {
    let body: String = pem.lines().filter(|l| !l.starts_with('-')).collect();
    let der = STANDARD.decode(body).unwrap();
    // элемент DER: его полная длина и длина заголовка
    fn size(d: &[u8]) -> (usize, usize) {
        if d[1] < 0x80 {
            return (2 + d[1] as usize, 2);
        }
        let head = 2 + (d[1] & 0x7f) as usize;
        (head + d[2..head].iter().fold(0, |len, b| (len << 8) | *b as usize), head)
    }
    // внутри tbsCertificate перед ключом: версия, номер, подпись, издатель, срок, владелец
    let tbs = &der[size(&der).1..];
    let mut rest = &tbs[size(tbs).1..];
    for _ in 0..6 {
        rest = &rest[size(rest).0..];
    }
    STANDARD.encode(Sha256::digest(&rest[..size(rest).0]))
}

struct Server {
    child: std::process::Child,
    reality: u16,
    hysteria: u16,
    reality_key: String,
    pin: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tcp_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// VLESS+Reality, Hysteria2 с Salamander и самоподписанным сертификатом и TLS-сайт, под который маскируется Reality.
fn server() -> Server {
    let keys = generate(&["reality-keypair"]);
    let key = |name: &str| keys.lines().find_map(|l| l.strip_prefix(name)).unwrap().trim().to_string();
    let pem = generate(&["tls-keypair", "x.test"]);
    let (private, cert) = pem.split_at(pem.find("-----BEGIN CERTIFICATE").unwrap());
    let (reality, site) = (tcp_port(), tcp_port());
    let hysteria = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let tls = json!({"enabled": true, "server_name": "x.test", "certificate": cert, "key": private});
    let config = json!({
        "log": {"level": "error"},
        "inbounds": [
            {"type": "vless", "listen": "127.0.0.1", "listen_port": reality, "users": [{"uuid": UUID, "flow": "xtls-rprx-vision"}],
             "tls": {"enabled": true, "server_name": "x.test", "reality": {"enabled": true,
                     "handshake": {"server": "127.0.0.1", "server_port": site}, "private_key": key("PrivateKey:"), "short_id": ["ab12"]}}},
            {"type": "vless", "listen": "127.0.0.1", "listen_port": site, "users": [{"uuid": UUID}], "tls": tls},
            {"type": "hysteria2", "listen": "127.0.0.1", "listen_port": hysteria, "users": [{"password": "right"}],
             "obfs": {"type": "salamander", "password": "mask"}, "tls": tls}
        ],
        "outbounds": [{"type": "direct"}]
    });
    let mut child = Command::new(bin().expect(NEEDS_BIN))
        .args(["run", "-c", "stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(config.to_string().as_bytes()).unwrap();
    let server = Server { child, reality, hysteria, reality_key: key("PublicKey:"), pin: key_pin(cert) };
    let started = Instant::now();
    while TcpStream::connect(("127.0.0.1", reality)).is_err() {
        assert!(started.elapsed() < Duration::from_secs(10), "сервер sing-box не запустился");
        std::thread::sleep(Duration::from_millis(50));
    }
    server
}

fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            std::thread::spawn(move || std::io::copy(&mut &s, &mut &s));
        }
    });
    port
}

/// Ссылка проходит весь путь программы: разбор, запуск sing-box, туннель; мегабайт туда и обратно.
async fn round_trip(link: &str, echo: u16) -> Result<(), String> {
    let e = ProxyEntry { id: "00000000beef".into(), name: "t".into(), proxy: parse_proxy(link)? };
    let dir = tempfile::tempdir().unwrap();
    let sb = SingBox::with_dir(bin(), dir.path().join("sb"));
    let ports: Ports = Default::default();
    let errs = sb.sync(std::slice::from_ref(&e), &ports);
    assert!(errs.is_empty(), "{errs:?}");
    sb.wait_ready(&e.id, &ports, Duration::from_secs(15)).expect("клиент sing-box не запустился");
    let sent: Vec<u8> = (0..1 << 20).map(|i| (i % 251) as u8).collect();
    let exchange = async {
        let tunnel = open_tunnel(&e.proxy, &ports, &e.id, &format!("127.0.0.1:{echo}"), Duration::from_secs(4)).await?;
        let (mut read, mut write) = tokio::io::split(tunnel);
        let mut back = vec![0; sent.len()];
        let (w, r) = tokio::join!(async { write.write_all(&sent).await?; write.flush().await }, read.read_exact(&mut back));
        w.and(r.map(drop)).map_err(|e| e.to_string())?;
        if back != sent {
            return Err("данные вернулись искажёнными".into());
        }
        Ok(())
    };
    tokio::time::timeout(Duration::from_secs(8), exchange).await.unwrap_or_else(|_| Err("нет ответа".into()))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
async fn reality_link_carries_data_and_refuses_wrong_secrets() {
    let (s, echo) = (server(), echo());
    // без fp в ссылке: рукопожатие идёт с отпечатком firefox
    let link = format!(
        "vless://{UUID}@localhost:{}?type=tcp&security=reality&pbk={}&sid=ab12&sni=x.test&flow=xtls-rprx-vision",
        s.reality, s.reality_key
    );
    round_trip(&link, echo).await.unwrap();
    for (from, to) in [(UUID, "00000000-0000-4000-8000-000000000000"), ("sid=ab12", "sid=cd34")] {
        assert!(round_trip(&link.replace(from, to), echo).await.is_err(), "{to}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
async fn hysteria_link_carries_data_and_enforces_password_and_pin() {
    let (s, echo) = (server(), echo());
    let encoded = |pin: &str| pin.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D");
    let pin = encoded(&s.pin);
    let base = format!("hysteria2://right@127.0.0.1:{}/?obfs=salamander&obfs-password=mask&sni=x.test", s.hysteria);
    let pinned = format!("{base}&pinSHA256={pin}");
    round_trip(&pinned, echo).await.unwrap();
    round_trip(&format!("{pinned}&insecure=1"), echo).await.unwrap();

    // отпечаток другого, тоже настоящего ключа
    let pem = generate(&["tls-keypair", "x.test"]);
    let other = encoded(&key_pin(&pem[pem.find("-----BEGIN CERTIFICATE").unwrap()..]));
    for (what, link) in [
        ("чужой пароль", pinned.replace("right@", "wrong@")),
        ("чужой ключ маскировки", pinned.replace("obfs-password=mask", "obfs-password=other")),
        ("чужой отпечаток", format!("{base}&pinSHA256={other}")),
        ("чужой отпечаток и insecure", format!("{base}&pinSHA256={other}&insecure=1")),
        ("самоподписанный без отпечатка", base.clone()),
    ] {
        assert!(round_trip(&link, echo).await.is_err(), "{what}");
    }
}

#[test]
#[ignore = "нужен SINGBOX, запуск с --include-ignored"]
fn configs_from_links_pass_sing_box_check() {
    let pin = STANDARD.encode([7u8; 32]);
    for link in [
        format!("vless://{UUID}@h.example.com:443?security=reality&pbk={}&sid=ab12&sni=x.test&flow=xtls-rprx-vision", "A".repeat(43)),
        format!("vless://{UUID}@h.example.com:443?type=raw&security=tls"),
        format!("vless://{UUID}@h.example.com:443?type=ws&security=tls&path=%2Fws&host=cdn.example.com"),
        format!("vless://{UUID}@h.example.com:443?type=grpc&serviceName=s&security=tls"),
        format!("vless://{UUID}@h.example.com:443?type=httpupgrade&host=cdn.example.com"),
        format!("vless://{UUID}@пример.рф:443?type=h2&security=tls&host=a.example.com,b.example.com&flow=xtls-rprx-vision-udp443"),
        format!("hysteria2://a:b@[2001:db8::1]/?obfs=salamander&obfs-password=m&insecure=1&pinSHA256={pin}"),
        "hy2://secret@h.example.com:8443".into(),
    ] {
        let config = config(&parse_link(&link).unwrap().unwrap().outbound, 18000);
        let out = sing_box(&["check", "-c", "stdin"], config.to_string().as_bytes());
        assert!(out.status.success(), "{link}: {}", String::from_utf8_lossy(&out.stderr));
    }
}
