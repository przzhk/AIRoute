//! The binary over real pipes. It is built with `fake-system` here (see Cargo.toml): the system proxy and the
//! environment are in memory. HOME and AIROUTE_HOME point at a temporary folder all the same.
#![cfg(all(unix, feature = "fake-system"))]

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Real-mode backends take the relay port range: one at a time.
static REAL: Mutex<()> = Mutex::new(());

struct Backend {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<Value>,
}

impl Backend {
    fn start(home: &Path, args: &[&str]) -> Backend {
        Backend::start_with(home, args, &[])
    }

    fn start_with(home: &Path, args: &[&str], env: &[(&str, &str)]) -> Backend {
        let mut child = Command::new(env!("CARGO_BIN_EXE_airoute-backend"))
            .args(args)
            .envs(env.iter().copied())
            .env("HOME", home)
            .env("AIROUTE_HOME", home)
            .env_remove("USERPROFILE")
            .env_remove("APPDATA")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in output.lines() {
                let value = serde_json::from_str(&line.unwrap()).expect("stdout carries only JSON");
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Backend { input: child.stdin.take(), child, lines }
    }

    fn next(&self) -> Value {
        self.lines.recv_timeout(Duration::from_secs(30)).expect("the backend says nothing")
    }

    fn ask(&mut self, id: u64, method: &str, params: Value) -> Value {
        let line = json!({ "type": "request", "id": id, "method": method, "params": params });
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
        loop {
            let v = self.next();
            if v["type"] == "response" && v["id"] == id {
                return v;
            }
        }
    }

    fn exit_code(&mut self) -> i32 {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code().unwrap_or(-1);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the backend did not exit");
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // only ever the child started above
        self.input.take();
        std::thread::sleep(Duration::from_millis(200));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn health(port: u64) -> String {
    let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port as u16)) else { return String::new() };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    let mut text = String::new();
    let _ = s.read_to_string(&mut text);
    text
}

#[test]
fn demo_touches_no_file_whatever_it_is_asked() {
    let home = tempfile::tempdir().unwrap();
    let mut demo = Backend::start(home.path(), &["--demo"]);
    assert_eq!(demo.next()["data"]["demo"], true);
    let file = home.path().join("export.json");
    let calls = [
        ("hello", json!({ "protocol": 1 })),
        ("add_proxy", json!({ "raw": "socks5://h.example:1080", "name": "x" })),
        ("set_option", json!({ "name": "envVars", "value": true })),
        ("set_extra_domains", json!({ "text": "poe.com" })),
        ("export_settings", json!({ "path": file, "withPasswords": true })),
        ("import_settings", json!({ "path": file })),
        ("open_log", json!({})),
        ("open_dir", json!({})),
        ("get_reputation", json!({})),
        ("get_app_icons", json!({ "refresh": true })),
        ("turn_off", json!({})),
    ];
    for (i, (method, params)) in calls.into_iter().enumerate() {
        let answer = demo.ask(i as u64, method, params);
        assert_eq!(answer["ok"], true, "{method}: {answer}");
    }
    assert_eq!(demo.ask(99, "shutdown", json!({}))["result"]["left"], json!([]));
    assert_eq!(demo.exit_code(), 0);
    assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
}

fn start_real(home: &Path) -> (Backend, Value) {
    let mut backend = Backend::start(home, &[]);
    assert_eq!(backend.next()["data"]["demo"], false);
    let hello = backend.ask(1, "hello", json!({ "protocol": 1 }));
    assert_eq!(hello["ok"], true, "{hello}");
    (backend, hello["result"]["state"].clone())
}

/// Adds an unreachable proxy on the loopback and switches routing on.
fn switch_on(backend: &mut Backend, protect: bool) -> u64 {
    let added = backend.ask(2, "add_proxy", json!({ "raw": "socks5://127.0.0.1:9", "name": "никуда" }));
    assert_eq!(added["ok"], true, "{added}");
    backend.ask(3, "set_option", json!({ "name": "protect", "value": protect }));
    let mut port = 0;
    until("the relay did not start", || {
        let state = backend.ask(4, "get_state", json!({}))["result"].clone();
        port = state["relayPort"].as_u64().unwrap();
        state["relayError"] == "" && health(port).contains("airoute")
    });
    let on = backend.ask(5, "set_option", json!({ "name": "togglePower", "value": true }));
    assert_eq!(on["result"]["state"]["on"], true, "{on}");
    port
}

#[test]
fn the_real_backend_starts_switches_and_leaves_nothing_behind() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, state) = start_real(home.path());
    assert_eq!(state["on"], false);
    let port = switch_on(&mut backend, true);

    let mut second = Backend::start(home.path(), &[]);
    let refused = second.next();
    assert_eq!((&refused["event"], &refused["data"]["code"]), (&json!("fatal"), &json!("already_running")));
    assert_eq!(second.exit_code(), 3);

    assert_eq!(backend.ask(9, "shutdown", json!({}))["result"]["left"], json!([]));
    assert_eq!(backend.exit_code(), 0);
    gone(home.path(), port);
}

/// Nobody holds the port, now or a moment later, and the watchdog did not have to step in.
fn gone(home: &Path, port: u64) {
    until("the port stayed busy", || health(port).is_empty());
    std::thread::sleep(Duration::from_secs(2));
    assert!(health(port).is_empty());
    assert!(!log(home).contains("держу порт релея"), "{}", log(home));
}

fn log(home: &Path) -> String {
    std::fs::read_to_string(home.join("AIRoute").join("service.log")).unwrap_or_default()
}

fn guarded(port: u64) {
    until("nobody holds the port", || health(port).contains("airoute guard"));
}

fn release(home: &Path, port: u64) {
    assert_eq!(Backend::start(home, &["release"]).exit_code(), 0);
    until("the watchdog did not let go", || health(port).is_empty());
    std::thread::sleep(Duration::from_secs(2));
    assert!(health(port).is_empty(), "somebody took the port again");
}

#[test]
fn a_killed_backend_leaves_its_port_guarded_until_the_next_one() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, true);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    guarded(port);

    let (mut next, state) = start_real(home.path());
    assert_eq!(state["relayPort"].as_u64(), Some(port));
    until("the new backend did not get the port back", || {
        let text = health(port);
        text.contains("airoute") && !text.contains("airoute guard")
    });
    assert_eq!(next.ask(9, "shutdown", json!({}))["result"]["left"], json!([]));
    assert_eq!(next.exit_code(), 0);
    until("the port stayed busy", || health(port).is_empty());
}

#[test]
fn release_ends_the_block_of_a_killed_backend() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, true);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    guarded(port);
    // AI addresses are refused, the rest of the PAC is still served
    assert!(health(port).contains("airoute guard"));
    release(home.path(), port);
}

#[test]
fn a_vanished_ui_keeps_the_block_and_an_update_only_with_protection() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    for (for_update, protect) in [(false, true), (false, false), (true, true), (true, false)] {
        let home = tempfile::tempdir().unwrap();
        let (mut backend, _) = start_real(home.path());
        let port = switch_on(&mut backend, protect);
        if for_update {
            assert_eq!(backend.ask(9, "shutdown", json!({ "forUpdate": true }))["ok"], true);
        } else {
            backend.input.take();
        }
        assert_eq!(backend.exit_code(), 0);
        if for_update && !protect {
            gone(home.path(), port);
        } else {
            guarded(port);
            release(home.path(), port);
        }
    }
}

/// The guard of a backend this test started: found among that backend's children only.
fn guard_of(backend: &Backend) -> String {
    let found = Command::new("pgrep").args(["-P", &backend.child.id().to_string(), "-f", " --serve "]).output().unwrap();
    let pid = String::from_utf8(found.stdout).unwrap().trim().to_string();
    assert!(pid.parse::<u32>().is_ok_and(|pid| pid > 1), "one guard child, got {pid:?}");
    pid
}

fn signal(pid: &str, name: &str) {
    assert!(Command::new("kill").args([name, pid]).status().unwrap().success());
}

#[test]
fn only_the_end_of_the_session_makes_a_holding_guard_give_way() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, true);
    let guard = guard_of(&backend);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    guarded(port);
    // "Quit" in Activity Monitor
    signal(&guard, "-TERM");
    until("the signal was not noticed", || log(home.path()).contains("продолжаю держать порт"));
    std::thread::sleep(Duration::from_secs(1));
    guarded(port);
    // the faked sign of a logout
    std::fs::write(home.path().join("AIRoute").join("session-ending"), "").unwrap();
    signal(&guard, "-TERM");
    until("the port stayed busy", || health(port).is_empty());
    assert!(log(home.path()).contains("сторож: возвращаю системные настройки"));
    // nothing brings the block back
    std::thread::sleep(Duration::from_secs(2));
    assert!(health(port).is_empty());
}

#[test]
fn a_killed_guard_of_a_dead_backend_is_replaced() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, true);
    let guard = guard_of(&backend);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    guarded(port);
    signal(&guard, "-KILL");
    until("no new guard", || log(home.path()).contains("запускаю нового"));
    guarded(port);
    release(home.path(), port);
}

#[cfg(target_os = "macos")]
mod freeze {
    pub use airoute_core::freeze::macos;
}

/// Dummy programs in `airoute-test-…` folders: the only ones a test build may signal.
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../../core/src/freeze/testing_mac.rs"]
mod dummies;

/// Backend, guard and deadman are all gone; only the record of what they froze is left.
#[cfg(target_os = "macos")]
#[test]
fn release_resumes_what_dead_guards_left_stopped() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let app = home.path().join("AIRoute");
    std::fs::create_dir_all(&app).unwrap();
    let folder = dummies::Folder::new();
    let (ours, reused) = (folder.dummy("ours"), folder.dummy("reused"));
    for dummy in [&ours, &reused] {
        signal(&dummy.pid().to_string(), "-STOP");
        assert!(!dummy.runs());
    }
    // the second one stands for a pid that now belongs to another process: its start time differs
    let held = json!([[ours.pid(), ours.created()], [reused.pid(), reused.created() + 1]]);
    let book = app.join("frozen-4294967294.json");
    std::fs::write(&book, json!({ "owner": 4294967294u32, "created": 1, "held": held }).to_string()).unwrap();

    assert_eq!(Backend::start(home.path(), &["release"]).exit_code(), 0);
    assert!(ours.runs());
    assert!(!reused.runs());
    assert!(!book.exists());
}

#[test]
fn a_vpn_over_the_settings_is_not_reported_as_working() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let mut backend = Backend::start_with(home.path(), &[], &[("AIROUTE_FAKE_VPN", "1")]);
    backend.ask(1, "hello", json!({ "protocol": 1 }));
    backend.ask(2, "add_proxy", json!({ "raw": "socks5://127.0.0.1:9", "name": "никуда" }));
    backend.ask(3, "set_option", json!({ "name": "togglePower", "value": true }));
    let mut state = Value::Null;
    until("the override was not noticed", || {
        state = backend.ask(4, "get_state", json!({}))["result"].clone();
        state["relayError"].to_string().contains("VPN")
    });
    assert_eq!(state["on"], false);
    assert!(state["applyErrors"].to_string().contains("VPN"), "{state}");
    assert!(state["relayError"].to_string().contains("VPN"), "{state}");
    backend.ask(9, "shutdown", json!({}));
    assert_eq!(backend.exit_code(), 0);
}

#[test]
fn passwords_the_keychain_refused_to_open_are_not_overwritten() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    backend.ask(9, "shutdown", json!({}));
    assert_eq!(backend.exit_code(), 0);
    // the fake system refuses to open anything marked "refused"
    let secret = "dpapi:refused-secret";
    let found = home.path().join("AIRoute").join("config.json");
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(&found).unwrap()).unwrap();
    saved["proxies"] = json!([{ "id": "p1", "name": "Home", "proxy": { "scheme": "http", "host": "127.0.0.1", "port": 9, "user": "u", "pass": secret } }]);
    saved["active"] = json!("p1");
    saved["proxycheck_key"] = json!("dpapi:refused-key");
    std::fs::write(&found, serde_json::to_vec(&saved).unwrap()).unwrap();

    let mut backend = Backend::start(home.path(), &[]);
    backend.ask(1, "hello", json!({ "protocol": 1 }));
    let state = backend.ask(2, "get_state", json!({}));
    assert!(state["result"]["applyErrors"].to_string().contains("Связка ключей"), "{state}");
    // any change saves the whole config
    assert_eq!(backend.ask(3, "set_option", json!({ "name": "theme", "value": "dark" }))["ok"], true);
    backend.ask(4, "shutdown", json!({}));
    assert_eq!(backend.exit_code(), 0);
    let after = std::fs::read_to_string(&found).unwrap();
    assert!(after.contains("\"dark\""), "nothing was saved: {after}");
    assert!(after.contains(secret) && after.contains("dpapi:refused-key"), "{after}");
}

#[test]
fn a_killed_backend_is_guarded_without_protection_too() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, false);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    guarded(port);
    release(home.path(), port);
}
