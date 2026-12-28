//! The envelope, the method list and the serve loop.

use airoute_backend::demo::{system_clock, DemoBackend};
use airoute_backend::protocol::{decode, read_lines, serve, Backend, Call, Outbox, METHODS};
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sink {
    fn lines(&self) -> Vec<Value> {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    async fn wait(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..500 {
            if let Some(v) = self.lines().into_iter().find(|v| wanted(v)) {
                return v;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        panic!("not received, got {:#?}", self.lines());
    }

    async fn response(&self, id: u64) -> Value {
        self.wait(|v| v["type"] == "response" && v["id"] == id).await
    }
}

fn request(id: u64, method: &str, params: Value) -> String {
    json!({ "type": "request", "id": id, "method": method, "params": params }).to_string()
}

#[test]
fn every_method_decodes_and_is_documented() {
    let login = json!({ "host": "h", "port": 22, "user": "u", "auth": { "password": "p" } });
    let params = |method: &str| match method {
        "hello" => json!({ "protocol": 1 }),
        "parse_proxy_cmd" => json!({ "raw": "" }),
        "add_proxy" => json!({ "raw": "", "name": "" }),
        "update_proxy" => json!({ "id": "", "raw": "", "name": "" }),
        "remove_proxy" | "set_active" | "ping_proxy" | "server_forget" => json!({ "id": "" }),
        "move_proxy" => json!({ "id": "", "up": true }),
        "set_option" => json!({ "name": "theme", "value": "dark" }),
        "set_extra_domains" => json!({ "text": "" }),
        "route_of" => json!({ "address": "" }),
        "export_settings" => json!({ "path": "", "withPasswords": false }),
        "import_settings" => json!({ "path": "" }),
        "set_reputation_key" => json!({ "key": "" }),
        "open_reputation_page" => json!({ "page": "droneBl" }),
        "restart_app" | "launch_app" => json!({ "id": "chatgpt" }),
        "close_apps" => json!({ "ids": ["claude"] }),
        "get_app_icons" => json!({ "refresh": true }),
        "install_tool" | "cancel_install" => json!({ "tool": "codexCli" }),
        "open_download_page" => json!({ "app": "claude" }),
        "server_connect" => json!({ "login": login, "trusted": null }),
        "server_new_password" => json!({ "password": "x" }),
        "server_remove" => json!({ "id": "s1", "login": login }),
        "server_cancel" => json!({ "undo": false }),
        "ui_error" => json!({ "msg": "" }),
        _ => Value::Null,
    };
    let documented = include_str!("../../docs/mac/ipc.md");
    for (i, method) in METHODS.iter().enumerate() {
        let decoded = decode(&request(i as u64, method, params(method)));
        assert!(decoded.is_ok(), "{method}: {:?}", decoded.err());
        assert!(documented.contains(&format!("| `{method}` |")), "{method} is not in docs/mac/ipc.md");
    }
}

#[test]
fn bad_requests_get_their_codes() {
    let code = |line: &str| decode(line).err().map(|r| (r.id, r.code));
    assert_eq!(code("nonsense"), Some((None, "parse")));
    assert_eq!(code(r#"{"id":3,"method":"get_state"}"#), Some((Some(3), "parse")));
    assert_eq!(code(&request(4, "format_disk", json!({}))), Some((Some(4), "unknown_method")));
    assert_eq!(code(&request(5, "set_active", json!({}))), Some((Some(5), "bad_params")));
    // params may be left out entirely
    assert!(matches!(decode(r#"{"type":"request","id":1,"method":"shutdown"}"#), Ok((1, Call::Shutdown { for_update: false }))));
    assert!(matches!(decode(&request(2, "set_option", json!({ "name": "togglePower", "value": null }))), Ok((2, Call::SetOption { .. }))));
}

#[test]
fn a_password_in_bad_params_is_not_echoed() {
    let login = json!({ "host": "h", "port": "hunter2", "user": "u", "auth": { "password": "hunter2" } });
    let refused = decode(&request(1, "server_connect", json!({ "login": login }))).err().unwrap();
    assert_eq!(refused.code, "bad_params");
    assert!(!refused.message.contains("hunter2"), "{}", refused.message);
}

struct Running {
    sink: Sink,
    input: mpsc::UnboundedSender<String>,
    served: tokio::task::JoinHandle<()>,
    out: Arc<Outbox>,
    writer: std::thread::JoinHandle<()>,
}

fn start<B: Backend>(make: impl FnOnce(Arc<Outbox>) -> Arc<B>) -> Running {
    let sink = Sink::default();
    let (out, writer) = Outbox::new(sink.clone());
    let (input, lines) = mpsc::unbounded_channel();
    let backend = make(out.clone());
    let served = tokio::spawn(serve(backend, out.clone(), lines, std::future::pending()));
    Running { sink, input, served, out, writer }
}

fn demo() -> Running {
    start(|out| DemoBackend::new(out, system_clock, 0))
}

impl Running {
    fn send(&self, id: u64, method: &str, params: Value) {
        self.input.send(request(id, method, params)).unwrap();
    }

    async fn end(self) -> Vec<Value> {
        drop(self.input);
        self.served.await.unwrap();
        self.out.close();
        self.writer.join().unwrap();
        self.sink.lines()
    }
}

#[tokio::test]
async fn the_handshake_opens_the_events() {
    let run = demo();
    let first = run.sink.wait(|_| true).await;
    assert_eq!((first["event"].as_str(), first["data"]["protocol"].as_u64()), (Some("hello"), Some(1)));

    // before hello: answered, but no events
    run.send(1, "set_active", json!({ "id": "p2" }));
    run.sink.response(1).await;
    assert!(run.sink.lines().iter().all(|v| v["event"] != "state"));

    run.send(2, "hello", json!({ "protocol": 2 }));
    assert_eq!(run.sink.response(2).await["error"]["code"], "protocol_mismatch");

    run.send(3, "hello", json!({ "protocol": 1 }));
    let hello = run.sink.response(3).await;
    assert_eq!(hello["result"]["demo"], true);
    assert_eq!(hello["result"]["state"]["active"], "p2");
    let shown = hello["result"]["state"]["revision"].as_u64().unwrap();
    let after = run.sink.wait(|v| v["event"] == "state").await;
    assert!(after["data"]["revision"].as_u64().unwrap() > shown);

    run.send(4, "set_active", json!({ "id": "nobody" }));
    let failed = run.sink.response(4).await;
    assert_eq!((&failed["ok"], &failed["error"]["code"]), (&json!(false), &json!("failed")));
    assert_eq!(failed["error"]["message"], "прокси не найден");
    run.end().await;
}

#[tokio::test]
async fn shutdown_is_answered_last() {
    let run = demo();
    run.send(9, "shutdown", json!({}));
    let answer = run.sink.response(9).await;
    assert_eq!(answer["result"], json!({ "left": [] }));
    let lines = run.end().await;
    assert_eq!(lines.last().unwrap()["id"], 9);
}

#[tokio::test]
async fn the_end_of_input_shuts_down_without_an_answer() {
    let lines = demo().end().await;
    assert!(lines.iter().all(|v| v["type"] != "response"));
}

struct Panics(Mutex<bool>);

impl Backend for Panics {
    fn demo(&self) -> bool {
        true
    }
    async fn call(self: Arc<Self>, _call: Call) -> Result<Value, String> {
        panic!("boom")
    }
    async fn shutdown(self: Arc<Self>, for_update: bool) -> Vec<String> {
        *self.0.lock().unwrap() = true;
        vec![format!("{for_update}")]
    }
}

#[tokio::test]
async fn a_vanished_ui_keeps_the_protection_and_a_signal_does_not() {
    for (signal, keep) in [(false, "true"), (true, "false")] {
        let backend = Arc::new(Records(Mutex::new(String::new())));
        let (out, _writer) = Outbox::new(Sink::default());
        let (input, lines) = mpsc::unbounded_channel::<String>();
        let quit = async move {
            if !signal {
                std::future::pending::<()>().await;
            }
        };
        if !signal {
            drop(input);
            serve(backend.clone(), out, lines, quit).await;
        } else {
            serve(backend.clone(), out, lines, quit).await;
            drop(input);
        }
        assert_eq!(*backend.0.lock().unwrap(), keep);
    }
}

struct Records(Mutex<String>);

impl Backend for Records {
    fn demo(&self) -> bool {
        true
    }
    async fn call(self: Arc<Self>, _call: Call) -> Result<Value, String> {
        Ok(Value::Null)
    }
    async fn shutdown(self: Arc<Self>, keep_protected: bool) -> Vec<String> {
        *self.0.lock().unwrap() = keep_protected.to_string();
        vec![]
    }
}

#[tokio::test]
async fn a_crashed_request_is_answered_and_the_backend_still_shuts_down() {
    let backend = Arc::new(Panics(Mutex::new(false)));
    let held = backend.clone();
    let run = start(|_| held);
    run.send(1, "get_state", json!({}));
    assert_eq!(run.sink.response(1).await["error"]["code"], "internal");
    run.send(2, "shutdown", json!({ "forUpdate": true }));
    assert_eq!(run.sink.response(2).await["result"]["left"], json!(["true"]));
    run.end().await;
    assert!(*backend.0.lock().unwrap());
}

#[tokio::test]
async fn the_demo_flows_answer_in_the_contract_shapes() {
    use airoute_contract::{Applied, ServerDone, ServerReply, State};
    let run = demo();
    let login = |host: &str, user: &str| json!({ "host": host, "port": 22, "user": user, "auth": { "password": "x" } });
    let result = |v: Value| {
        assert_eq!(v["ok"], true, "{v}");
        v["result"].clone()
    };
    run.send(1, "server_connect", json!({ "login": login("changed.example", "root") }));
    let reply: ServerReply = serde_json::from_value(result(run.sink.response(1).await)).unwrap();
    assert!(matches!(reply, ServerReply::KeyChanged { .. }));
    run.send(2, "server_connect", json!({ "login": login("203.0.113.10", "root") }));
    let reply: ServerReply = serde_json::from_value(result(run.sink.response(2).await)).unwrap();
    assert!(matches!(reply, ServerReply::Ready(_)));
    run.send(3, "server_install", Value::Null);
    let done: ServerDone = serde_json::from_value(result(run.sink.response(3).await)).unwrap();
    let ServerDone::Works(applied) = done else { panic!("{done:?}") };
    assert_eq!(applied.state.servers.len(), 2);
    run.send(4, "turn_off", Value::Null);
    let applied: Applied = serde_json::from_value(result(run.sink.response(4).await)).unwrap();
    assert!(!applied.state.on && applied.state.country.is_empty());
    run.send(5, "set_option", json!({ "name": "togglePower", "value": null }));
    let applied: Applied = serde_json::from_value(result(run.sink.response(5).await)).unwrap();
    assert!(applied.state.on);
    run.send(6, "get_state", Value::Null);
    let _: State = serde_json::from_value(result(run.sink.response(6).await)).unwrap();
    run.end().await;
}

#[test]
fn a_line_reader_ends_with_its_input() {
    let mut lines = read_lines(std::io::Cursor::new(b"a\nb".to_vec()));
    assert_eq!(lines.blocking_recv().as_deref(), Some("a"));
    assert_eq!(lines.blocking_recv().as_deref(), Some("b"));
    assert_eq!(lines.blocking_recv(), None);
}
