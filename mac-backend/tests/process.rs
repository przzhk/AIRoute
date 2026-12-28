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
        let mut child = Command::new(env!("CARGO_BIN_EXE_airoute-backend"))
            .args(args)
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

    // closing stdin is enough to shut down
    backend.input.take();
    assert_eq!(backend.exit_code(), 0);
    until("the port stayed busy", || health(port).is_empty());
}

#[test]
fn a_killed_backend_leaves_its_port_guarded_until_the_next_one() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, true);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    until("nobody holds the port", || health(port).contains("airoute guard"));

    let (mut next, state) = start_real(home.path());
    assert_eq!(state["relayPort"].as_u64(), Some(port));
    until("the new backend did not get the port back", || {
        let text = health(port);
        text.contains("airoute") && !text.contains("airoute guard")
    });
    assert_eq!(next.ask(9, "shutdown", json!({}))["result"]["left"], json!([]));
    assert_eq!(next.exit_code(), 0);
}

#[test]
fn without_protection_a_killed_backend_is_cleaned_up_at_once() {
    let _one = REAL.lock().unwrap_or_else(|e| e.into_inner());
    let home = tempfile::tempdir().unwrap();
    let (mut backend, _) = start_real(home.path());
    let port = switch_on(&mut backend, false);
    backend.child.kill().unwrap();
    backend.child.wait().unwrap();
    let log = home.path().join("AIRoute").join("service.log");
    until("the watchdog did not restore the settings", || {
        std::fs::read_to_string(&log).is_ok_and(|t| t.contains("сторож: возвращаю системные настройки"))
    });
    assert!(health(port).is_empty());
}
