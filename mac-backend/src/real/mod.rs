//! The real backend: src-tauri without Tauri. The logic is copied, not shared, so that the Windows program stays as it is.

mod commands;
mod engine;
pub mod guard;
mod server;

use crate::protocol::{Backend, Call, Leave, Outbox};
use airoute_contract::{FrozenView, LatencyPoint, LinkEvent, LinkView};
use airoute_core::config::{self, Config};
use airoute_core::link::engine::Link;
use airoute_core::relay::Relay;
use airoute_core::singbox::{Ports, SingBox};
use airoute_core::lock;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::Notify;

#[derive(Clone, Debug, PartialEq)]
enum RelayState {
    Starting,
    Ready(u16),
    Failed(String),
    Stopped,
}

type Job = Box<dyn FnOnce() + Send>;

/// Settings change one at a time, off the async workers (src-tauri/src/queue.rs).
struct SettingsQueue(Sender<Job>);

impl SettingsQueue {
    fn start(rt: Handle) -> std::io::Result<Self> {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new().name("settings".into()).spawn(move || {
            let _rt = rt.enter();
            for job in rx {
                let _ = catch_unwind(AssertUnwindSafe(job));
            }
        })?;
        Ok(SettingsQueue(tx))
    }

    fn post(&self, job: impl FnOnce() + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }
}

pub struct App {
    rt: Handle,
    out: Arc<Outbox>,
    /// The relay was asked to quit (`release`, a newer copy).
    pub quit: Arc<Notify>,
    apply: Mutex<()>,
    revision: AtomicU64,
    on_since: AtomicI64,
    relay: Mutex<Option<Relay>>,
    relay_state: Mutex<RelayState>,
    listener: Mutex<Option<tokio::task::JoinHandle<()>>>,
    singbox: SingBox,
    latency: Mutex<VecDeque<LatencyPoint>>,
    country: Mutex<String>,
    ip: Mutex<String>,
    link: Mutex<LinkView>,
    engine: OnceLock<Link>,
    protect: AtomicBool,
    apply_errors: Mutex<Vec<String>>,
    frozen: Mutex<Vec<FrozenView>>,
    released: AtomicBool,
    events: Mutex<VecDeque<LinkEvent>>,
    settings: SettingsQueue,
    stand_in: Mutex<Option<guard::StandIn>>,
    stats_wanted: AtomicBool,
    auto_check: AtomicU32,
    auto_check_changed: Notify,
}

impl App {
    /// Must be called inside a tokio runtime.
    pub fn new(out: Arc<Outbox>) -> Result<Arc<App>, String> {
        let rt = Handle::current();
        let settings = SettingsQueue::start(rt.clone()).map_err(|e| e.to_string())?;
        Ok(Arc::new(App {
            rt,
            out,
            quit: Arc::new(Notify::new()),
            apply: Mutex::new(()),
            revision: AtomicU64::new(1),
            on_since: AtomicI64::new(0),
            relay: Mutex::new(None),
            relay_state: Mutex::new(RelayState::Starting),
            listener: Mutex::new(None),
            singbox: SingBox::new(find_singbox()),
            latency: Mutex::new(VecDeque::new()),
            country: Mutex::new(String::new()),
            ip: Mutex::new(String::new()),
            link: Mutex::new(LinkView::default()),
            engine: OnceLock::new(),
            protect: AtomicBool::new(true),
            apply_errors: Mutex::new(Vec::new()),
            frozen: Mutex::new(Vec::new()),
            released: AtomicBool::new(false),
            events: Mutex::new(VecDeque::new()),
            settings,
            stand_in: Mutex::new(None),
            stats_wanted: AtomicBool::new(false),
            auto_check: AtomicU32::new(0),
            auto_check_changed: Notify::new(),
        }))
    }

    /// The order of start (src-tauri `setup`). An error means nothing was touched.
    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        resume_frozen();
        let (repaired, c) = Config::recover().and_then(|said| load().map(|c| (said, c)))?;
        self.singbox.set_log(Arc::new(log_message));
        self.singbox.cleanup_stale();
        airoute_core::tools::stale::start(&c);
        airoute_core::integrations::drop_old_copies(&config::app_dir().join("backups"));
        // routing is on from the last run: watched from the first moment, before the port is taken back
        if c.system_pac {
            guard::keep(c.relay_port);
        }
        self.start_relay_in_background(c.relay_port);
        if let Some(said) = repaired {
            log_line(&said);
            self.notify("AIRoute: настройки восстановлены", &said);
        }
        self.start_background();
        Ok(())
    }

    fn apply_guard(&self) -> MutexGuard<'_, ()> {
        lock(&self.apply)
    }

    fn next_revision(&self) -> u64 {
        self.revision.fetch_add(1, Ordering::Relaxed)
    }

    fn track_on(&self, on: bool) -> i64 {
        if on {
            let now = chrono::Utc::now().timestamp_millis();
            let _ = self.on_since.compare_exchange(0, now, Ordering::SeqCst, Ordering::SeqCst);
        } else {
            self.on_since.store(0, Ordering::SeqCst);
        }
        self.on_since.load(Ordering::SeqCst)
    }

    fn relay_state(&self) -> RelayState {
        lock(&self.relay_state).clone()
    }

    fn set_relay_state(&self, state: RelayState) {
        *lock(&self.relay_state) = state;
    }

    fn stopped(&self) -> bool {
        self.relay_state() == RelayState::Stopped
    }

    fn listener_running(&self) -> bool {
        lock(&self.listener).as_ref().is_some_and(|task| !task.is_finished())
    }

    fn relay_ready(&self, port: u16) -> bool {
        self.relay_state() == RelayState::Ready(port) && self.listener_running()
    }

    /// The port is held by a stand-in: routes stay, AI services stay closed.
    fn keep_routes(&self, c: &Config) -> bool {
        c.protect && c.relay_port > 0 && matches!(self.relay_state(), RelayState::Starting | RelayState::Failed(_))
    }

    fn singbox_ports(&self) -> Option<Ports> {
        lock(&self.relay).as_ref().map(|r| r.singbox_ports.clone())
    }

    fn notify(&self, title: &str, body: &str) {
        if load().map(|c| c.notify).unwrap_or(true) {
            self.out.event("notify", json!({ "title": title, "body": body }));
        }
    }

    /// Runs `job` on the settings thread.
    async fn in_settings<T: Send + 'static>(self: &Arc<Self>, job: impl FnOnce(&Arc<App>) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let app = self.clone();
        self.settings.post(move || {
            let _ = tx.send(job(&app));
        });
        rx.await.unwrap_or_else(|_| Err("Внутренний сбой AIRoute. Подробности в журнале.".into()))
    }

    async fn blocking<T: Send + 'static>(self: &Arc<Self>, job: impl FnOnce(&Arc<App>) -> T + Send + 'static) -> Result<T, String> {
        let app = self.clone();
        tokio::task::spawn_blocking(move || job(&app)).await.map_err(|e| e.to_string())
    }
}

impl Backend for App {
    fn demo(&self) -> bool {
        false
    }

    async fn call(self: Arc<Self>, call: Call) -> Result<Value, String> {
        self.command(call).await
    }

    fn greeted(&self) {
        // the relay may have come up between the hello response and now
        self.stats_wanted.store(true, Ordering::SeqCst);
    }

    async fn shutdown(self: Arc<Self>, why: Leave) -> Vec<String> {
        let stopping = self.blocking(move |app| app.stop(why));
        stopping.await.unwrap_or_else(|e| vec![e])
    }
}

fn load() -> Result<Config, String> {
    let mut c = Config::load()?;
    c.ensure_token();
    Ok(c)
}

fn find_singbox() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("sing-box")).filter(|p| p.is_file())
}

const JOURNAL_LIMIT: u64 = 1024 * 1024;

/// A line of the service log (and of stderr). Over the limit the older half is dropped.
fn log_line(text: &str) {
    static WRITING: Mutex<()> = Mutex::new(());
    eprintln!("{text}");
    let _guard = lock(&WRITING);
    let path = config::log_path();
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(file, "{} {text}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > JOURNAL_LIMIT) {
        if let Ok(all) = std::fs::read(&path) {
            let tail = &all[all.len() / 2..];
            let first = tail.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
            let _ = airoute_core::owned::write_atomic(&path, &tail[first..]);
        }
    }
}

fn log_message(s: String) {
    log_line(&s);
}

fn lock_path() -> PathBuf {
    config::app_dir().join("backend.lock")
}

fn lock_file(wait: Duration) -> Option<File> {
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_path()).ok()?;
    let started = Instant::now();
    loop {
        if file.try_lock().is_ok() {
            return Some(file);
        }
        if started.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Who looked after the settings last. A watchdog of an earlier owner compares it with what it saw at its start,
/// so that it never has to guess from timing whether somebody took over.
fn sign(mut file: &File, role: &str) {
    let now = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let _ = file.set_len(0).and_then(|()| write!(file, "{role} {} {now}", std::process::id()));
}

fn owner() -> String {
    std::fs::read_to_string(lock_path()).unwrap_or_default()
}

const RELEASED: &str = "released";

/// One backend at a time. The returned file holds the lock until it is dropped.
pub fn instance_lock(wait: Duration) -> Option<File> {
    let file = lock_file(wait)?;
    sign(&file, "backend");
    Some(file)
}

/// Resumes what a dead guard left stopped (`frozen-<pid>.json`).
fn resume_frozen() {
    #[cfg(target_os = "macos")]
    {
        let resumed = airoute_core::freeze::macos::recover();
        if resumed > 0 {
            log_line(&format!("отпущено замороженных процессов: {resumed}"));
        }
    }
}

/// `airoute-backend release`: give the system its settings back. Returns what could not be restored.
pub fn release_system() -> Vec<String> {
    let c = load().unwrap_or_else(|e| {
        log_line(&format!("при возврате настроек они не прочитаны: {e}"));
        Config::default()
    });
    let mut held = lock_file(Duration::ZERO);
    if held.is_none() {
        // a running backend leaves by itself when asked through its relay
        airoute_core::relay::request_quit(c.relay_port, &c.token);
        held = lock_file(Duration::from_secs(10));
    }
    // whatever was killed, what it had frozen is written down; a reused pid is recognised by its start time
    resume_frozen();
    let left = airoute_core::apply::suspend(&c);
    for m in &left {
        log_line(&format!("при возврате настроек: {m}"));
    }
    if let Err(e) = airoute_core::platform::keep_run_once(false) {
        log_line(&format!("запуск после перезагрузки: {e}"));
    }
    // a watchdog holding the port for a dead backend lets go only when this says the settings are back
    if let Some(file) = held.as_ref().filter(|_| left.is_empty()) {
        sign(file, RELEASED);
    }
    drop(held);
    left
}
