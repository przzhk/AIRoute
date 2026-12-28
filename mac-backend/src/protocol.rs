//! Envelope, method list and the serve loop shared by the real and the demo backend.

use airoute_contract::{AppId, Installable, RepPage, ServerLogin};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::future::Future;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tokio::sync::{mpsc, Notify};

pub const PROTOCOL: u32 = 1;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Every method with its parameters. `hello` and `shutdown` are answered by the serve loop.
#[derive(Debug, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Call {
    Hello { protocol: u32 },
    Shutdown {
        #[serde(default)]
        for_update: bool,
    },
    GetState {},
    ParseProxyCmd { raw: String },
    AddProxy { raw: String, name: String },
    UpdateProxy { id: String, raw: String, name: String },
    RemoveProxy { id: String },
    SetActive { id: String },
    MoveProxy { id: String, up: bool },
    PingProxy { id: String },
    SetOption {
        name: String,
        #[serde(default)]
        value: Value,
    },
    SetExtraDomains { text: String },
    TurnOff {},
    RouteOf { address: String },
    ExportSettings { path: String, with_passwords: bool },
    ImportSettings { path: String },
    OpenLog {},
    OpenDir {},
    RunChecks {},
    RunSpeed {},
    GetStats {},
    ResetStats {},
    GetLatency {},
    GetEvents {},
    RetryLink {},
    ReleaseFrozen {},
    SessionEnding {},
    GetReputation {},
    CheckReputation {},
    SetReputationKey { key: String },
    OpenReputationPage { page: RepPage },
    RestartApp { id: AppId },
    LaunchApp { id: AppId },
    CloseApps { ids: Vec<AppId> },
    GetAppIcons { refresh: bool },
    GetInstalledApps {},
    CheckPrograms {},
    InstallTool { tool: Installable },
    CancelInstall { tool: Installable },
    AppOffers {},
    OpenDownloadPage { app: AppId },
    ServerConnect { login: ServerLogin, trusted: Option<String> },
    ServerNewPassword { password: String },
    ServerInstall {},
    ServerCheck {},
    ServerRemove { id: String, login: ServerLogin, trusted: Option<String> },
    ServerForget { id: String },
    ServerCancel { undo: bool },
    ServerRelease {},
    UiError { msg: String },
}

pub const METHODS: &[&str] = &[
    "hello", "shutdown", "get_state", "parse_proxy_cmd", "add_proxy", "update_proxy", "remove_proxy", "set_active", "move_proxy",
    "ping_proxy", "set_option", "set_extra_domains", "turn_off", "route_of", "export_settings", "import_settings", "open_log",
    "open_dir", "run_checks", "run_speed", "get_stats", "reset_stats", "get_latency", "get_events", "retry_link", "release_frozen",
    "session_ending",
    "get_reputation", "check_reputation", "set_reputation_key", "open_reputation_page", "restart_app", "launch_app", "close_apps",
    "get_app_icons", "get_installed_apps", "check_programs", "install_tool", "cancel_install", "app_offers", "open_download_page",
    "server_connect", "server_new_password", "server_install", "server_check", "server_remove", "server_forget", "server_cancel",
    "server_release", "ui_error",
];

#[derive(Debug, PartialEq)]
pub struct Rejected {
    pub id: Option<u64>,
    pub code: &'static str,
    pub message: String,
}

/// One input line into a request id and a typed call.
pub fn decode(line: &str) -> Result<(u64, Call), Rejected> {
    let reject = |id, code, message: &str| Rejected { id, code, message: message.to_string() };
    let value: Value = serde_json::from_str(line).map_err(|e| reject(None, "parse", &format!("not JSON: {e}")))?;
    let id = value.get("id").and_then(Value::as_u64);
    let method = value.get("method").and_then(Value::as_str);
    let (Some(id), Some("request"), Some(method)) = (id, value.get("type").and_then(Value::as_str), method) else {
        return Err(reject(id, "parse", "expected {\"type\":\"request\",\"id\":N,\"method\":\"…\"}"));
    };
    if !METHODS.contains(&method) {
        return Err(reject(Some(id), "unknown_method", &format!("unknown method {method}")));
    }
    let params = match value.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(p) => p.clone(),
    };
    // serde's message can quote a value from params, and params can hold passwords
    Call::deserialize(json!({ "method": method, "params": params }))
        .map(|call| (id, call))
        .map_err(|_| reject(Some(id), "bad_params", &format!("bad params for {method}")))
}

/// The only writer of stdout. Events are held back until the UI has said `hello`.
pub struct Outbox {
    lines: Mutex<Option<Sender<String>>>,
    greeted: AtomicBool,
    /// Fires when stdout can no longer be written: the UI is gone.
    pub broken: Arc<Notify>,
}

impl Outbox {
    /// Writes to `out` on its own thread. The handle finishes after `close`.
    pub fn new(mut out: impl Write + Send + 'static) -> (Arc<Outbox>, JoinHandle<()>) {
        let (tx, rx) = channel::<String>();
        let broken = Arc::new(Notify::new());
        let gone = broken.clone();
        let writer = std::thread::spawn(move || {
            for line in rx {
                if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
                    gone.notify_one();
                    break;
                }
            }
        });
        (Arc::new(Outbox { lines: Mutex::new(Some(tx)), greeted: AtomicBool::new(false), broken }), writer)
    }

    fn send(&self, value: Value) {
        if let Some(tx) = airoute_core::lock(&self.lines).as_ref() {
            let _ = tx.send(format!("{value}\n"));
        }
    }

    pub fn close(&self) {
        airoute_core::lock(&self.lines).take();
    }

    /// An event sent whether or not the UI has said `hello` (only `hello` and `fatal`).
    pub fn announce(&self, event: &str, data: impl Serialize) {
        self.send(json!({ "type": "event", "event": event, "data": data }));
    }

    pub fn event(&self, event: &str, data: impl Serialize) {
        if self.greeted.load(Ordering::SeqCst) {
            self.announce(event, data);
        }
    }

    pub fn ok(&self, id: u64, result: Value) {
        self.send(json!({ "type": "response", "id": id, "ok": true, "result": result }));
    }

    pub fn error(&self, id: Option<u64>, code: &str, message: &str) {
        self.send(json!({ "type": "response", "id": id, "ok": false, "error": { "code": code, "message": message } }));
    }
}

/// Why the backend is stopping; it decides what happens to the system settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// `shutdown`, a signal, a request on the relay: everything is handed back.
    Quit,
    /// `shutdown` with `forUpdate`: protected routing stays closed for the new version.
    Update,
    /// The UI is gone without saying `shutdown`: the same as a crash, routing stays closed.
    Vanished,
}

pub trait Backend: Send + Sync + 'static {
    fn demo(&self) -> bool;
    /// Everything except `hello` and `shutdown`. An error is a message for the user.
    fn call(self: Arc<Self>, call: Call) -> impl Future<Output = Result<Value, String>> + Send;
    /// The UI has its first state and now receives events.
    fn greeted(&self) {}
    /// Returns what could not be restored.
    fn shutdown(self: Arc<Self>, why: Leave) -> impl Future<Output = Vec<String>> + Send;
}

pub fn value(v: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// Lines of stdin (or any reader) as a channel; the channel closes at EOF.
pub fn read_lines(input: impl BufRead + Send + 'static) -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in input.split(b'\n') {
            let Ok(line) = line else { break };
            if tx.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                break;
            }
        }
    });
    rx
}

async fn hello<B: Backend>(backend: Arc<B>, out: Arc<Outbox>, id: u64, protocol: u32) {
    if protocol != PROTOCOL {
        return out.error(Some(id), "protocol_mismatch", &format!("backend speaks protocol {PROTOCOL}"));
    }
    match backend.clone().call(Call::GetState {}).await {
        Ok(state) => {
            out.ok(id, json!({ "protocol": PROTOCOL, "version": VERSION, "demo": backend.demo(), "state": state }));
            out.greeted.store(true, Ordering::SeqCst);
            backend.greeted();
        }
        Err(e) => out.error(Some(id), "failed", &e),
    }
}

fn dispatch<B: Backend>(backend: &Arc<B>, out: &Arc<Outbox>, id: u64, call: Call) {
    let (backend, out) = (backend.clone(), out.clone());
    tokio::spawn(async move {
        if let Call::Hello { protocol } = call {
            return hello(backend, out, id, protocol).await;
        }
        // its own task: a panic in one request must not leave it unanswered
        match tokio::spawn(backend.call(call)).await {
            Ok(Ok(result)) => out.ok(id, result),
            Ok(Err(message)) => out.error(Some(id), "failed", &message),
            Err(e) => {
                eprintln!("request {id} crashed: {e}");
                out.error(Some(id), "internal", "Внутренний сбой AIRoute.");
            }
        }
    });
}

/// Runs until `shutdown`, EOF, a broken stdout (both: the UI is gone) or `quit`; then shuts the backend down.
pub async fn serve<B: Backend>(backend: Arc<B>, out: Arc<Outbox>, mut lines: mpsc::UnboundedReceiver<String>, quit: impl Future<Output = ()>) {
    out.announce("hello", json!({ "protocol": PROTOCOL, "version": VERSION, "demo": backend.demo(), "pid": std::process::id() }));
    tokio::pin!(quit);
    let broken = out.broken.clone();
    let (answer, why) = loop {
        let line = tokio::select! {
            line = lines.recv() => line,
            () = &mut quit => break (None, Leave::Quit),
            () = broken.notified() => None,
        };
        let Some(line) = line else { break (None, Leave::Vanished) };
        if line.trim().is_empty() {
            continue;
        }
        match decode(&line) {
            Ok((id, Call::Shutdown { for_update })) => break (Some(id), if for_update { Leave::Update } else { Leave::Quit }),
            Ok((id, call)) => dispatch(&backend, &out, id, call),
            Err(r) => out.error(r.id, r.code, &r.message),
        }
    };
    let stopping = backend.shutdown(why);
    tokio::pin!(stopping);
    let mut open = true;
    let left = loop {
        tokio::select! {
            left = &mut stopping => break left,
            line = lines.recv(), if open => match line.as_deref().map(decode) {
                Some(Ok((id, _))) => out.error(Some(id), "shutting_down", "AIRoute завершает работу"),
                Some(Err(_)) => {}
                None => open = false,
            },
        }
    };
    if let Some(id) = answer {
        out.ok(id, json!({ "left": left }));
    }
}
