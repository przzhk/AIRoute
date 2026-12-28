//! What keeps the proxy settings from pointing at a dead relay.
//!
//! * `StandIn` (src-tauri/src/pac_guard.rs): inside the backend, holds the port while the relay is down.
//! * The watchdog process `airoute-backend guard`: a child in its own process group, holding the read end of a pipe.
//!   If the backend dies without saying "dismiss" (crash, SIGKILL, forUpdate, UI gone) while routing is on, it
//!   holds the relay port and refuses AI addresses, with no time limit, until a new backend takes the port or
//!   `release` is run (as core/src/freeze/guard.rs does on Windows). A logout or restart gives the settings back.
//!   With routing off it only puts the settings in order.
//!
//! Freezing AI programs is not wired yet: it arrives with the macOS freeze work (core `platform::hold`), and
//! `NoFreeze` stands in for it.

use super::{load, lock_file, log_line, owner, RELEASED};
use airoute_core::config::Config;
use airoute_core::link::{Freeze, FrozenView};
use airoute_core::lock;
use airoute_core::relay::{guard_serves, request_quit, stand_in};
use std::io::{BufRead, Write};
use std::net::TcpListener;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const DISMISS: &str = "dismiss";
/// A signal this close before the backend's death means the session is ending, not someone poking the watchdog.
const SESSION_END: Duration = Duration::from_secs(30);

pub struct NoFreeze;

impl Freeze for NoFreeze {
    fn freeze(&self) -> Vec<FrozenView> {
        Vec::new()
    }
    fn thaw(&self) -> usize {
        0
    }
}

static WATCHDOG: Mutex<Option<Child>> = Mutex::new(None);

/// Starts the watchdog unless it already runs, and tells it the relay port (it may find the config unreadable).
pub fn keep(port: u16) {
    static FAILED: AtomicBool = AtomicBool::new(false);
    let mut held = lock(&WATCHDOG);
    if !held.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) {
        let spawned = std::env::current_exe().and_then(|exe| {
            // no inherited stdout or stderr: the UI must see them close when the backend dies
            Command::new(exe).arg("guard").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()
        });
        match spawned {
            Ok(child) => {
                FAILED.store(false, Ordering::SeqCst);
                *held = Some(child);
            }
            Err(e) => {
                if !FAILED.swap(true, Ordering::SeqCst) {
                    log_line(&format!("сторож не запустился: {e}"));
                }
            }
        }
    }
    if let Some(pipe) = held.as_mut().and_then(|child| child.stdin.as_mut()) {
        let _ = writeln!(pipe, "port {port}");
    }
}

/// The settings are back where they were: the watchdog has nothing to do.
pub fn dismiss() {
    let Some(mut child) = lock(&WATCHDOG).take() else { return };
    if let Some(mut pipe) = child.stdin.take() {
        let _ = writeln!(pipe, "{DISMISS}");
    }
    let _ = child.wait();
}

/// The watchdog process itself. `signalled` is when it was last asked to terminate. Needs no tokio.
pub fn run(signalled: &Mutex<Option<Instant>>) {
    // the backend that started us, and still holds the lock
    let parent = owner();
    let mut told = 0;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line == DISMISS {
            return;
        }
        if let Some(port) = line.strip_prefix("port ").and_then(|p| p.parse().ok()) {
            told = port;
        }
    }
    let died = Instant::now();
    lock(signalled).take_if(|at| died.duration_since(*at) > SESSION_END);
    let ending = || lock(signalled).is_some();

    let read = Config::load();
    // "protect" does not matter here; settings that cannot be read are taken as routed: better closed than open
    let (hold, port) = match &read {
        Ok(c) => (c.system_pac, if told > 0 { told } else { c.relay_port }),
        Err(_) => (true, told),
    };
    if hold && port > 0 && !ending() {
        log_line("сторож: AIRoute закрылся без прощания, держу порт релея до следующего запуска");
        while !ending() && owner() == parent {
            // returns when a new backend asks for the port, after `release`, or if the port cannot be had
            stand_in(port, || !ending() && !owner().starts_with(RELEASED));
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    // a later backend or `release` has taken the settings over, or is just doing so
    let Some(_alone) = lock_file(Duration::ZERO) else { return };
    if owner() != parent {
        return;
    }
    log_line("сторож: возвращаю системные настройки");
    let left = airoute_core::apply::suspend(&read.unwrap_or_default());
    for m in &left {
        log_line(&format!("сторож: {m}"));
    }
    if left.is_empty() {
        let _ = airoute_core::platform::keep_run_once(false);
    }
}

pub struct StandIn {
    wanted: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    port: u16,
    token: String,
}

impl StandIn {
    pub fn start(port: u16, token: String) -> StandIn {
        let wanted = Arc::new(AtomicBool::new(true));
        let still = wanted.clone();
        let thread = std::thread::spawn(move || {
            while still.load(Ordering::SeqCst) {
                stand_in(port, || still.load(Ordering::SeqCst));
            }
        });
        StandIn { wanted, thread: Some(thread), port, token }
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::SeqCst);
        if guard_serves(self.port) {
            request_quit(self.port, &self.token);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A watchdog of a backend that died may still hold the port.
pub fn take_port_back(port: u16, token: &str) {
    if port > 0 && !port_free(port) && guard_serves(port) && request_quit(port, token) {
        log_line("сторож вернул порт релея");
        wait_port(port);
    }
}

/// The token for `take_port_back` from the saved config.
pub fn take_saved_port_back(port: u16) {
    if let Ok(c) = load() {
        take_port_back(port, &c.token);
    }
}

fn port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

fn wait_port(port: u16) {
    let started = Instant::now();
    while port > 0 && !port_free(port) && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
}
