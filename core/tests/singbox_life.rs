//! Жизненный цикл sing-box (P2-02, P3-01): готовность, повтор при занятом порте,
//! ранний выход, удаление временных файлов. Нужен настоящий sing-box: переменная SINGBOX
//! или src-tauri/binaries/sing-box-x86_64-unknown-linux-gnu.

use airoute_core::config::ProxyEntry;
use airoute_core::proxy::parse_proxy;
use airoute_core::singbox::{LogFn, Ports, SingBox};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
    let fake = if cfg!(windows) { PathBuf::from("cmd.exe") } else { PathBuf::from("/bin/false") };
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
        let error = tokio::runtime::Runtime::new().unwrap().block_on(r.tunnel("x.test:1")).err().unwrap();
        assert_eq!(error, "VLESS ещё не запущен (sing-box не стартовал)");
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    }
}
