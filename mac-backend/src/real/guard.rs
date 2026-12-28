//! What keeps the proxy settings from pointing at a dead relay.
//!
//! * `StandIn` (src-tauri/src/pac_guard.rs): inside the backend, holds the port while the relay is down.
//! * The watchdog process `airoute-backend guard`: a child in its own process group, holding the read end of a pipe.
//!   If the backend dies without saying "dismiss" (crash, SIGKILL), it holds the port for a while if protection
//!   is on, and restores the system settings if no new backend took over.
//!
//! Freezing AI programs is not wired yet: it arrives with the macOS freeze work (core `platform::hold`), and
//! `NoFreeze` stands in for it.

use super::{instance_lock, load, log_line};
use airoute_core::config::Config;
use airoute_core::link::{Freeze, FrozenView};
use airoute_core::lock;
use airoute_core::relay::{guard_serves, request_quit, stand_in};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const DISMISS: &str = "dismiss";
/// How long a dead backend's port is held before the settings are given back.
const GRACE: Duration = Duration::from_secs(60);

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

/// Starts the watchdog unless it already runs.
pub fn keep() {
    static FAILED: AtomicBool = AtomicBool::new(false);
    let mut held = lock(&WATCHDOG);
    if held.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) {
        return;
    }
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

/// The settings are back where they were: the watchdog has nothing to do.
pub fn dismiss() {
    let Some(mut child) = lock(&WATCHDOG).take() else { return };
    if let Some(mut pipe) = child.stdin.take() {
        let _ = writeln!(pipe, "{DISMISS}");
    }
    let _ = child.wait();
}

/// The watchdog process itself.
pub fn run() {
    let mut said = String::new();
    let _ = std::io::stdin().read_to_string(&mut said);
    if said.lines().any(|l| l == DISMISS) {
        return;
    }
    let read = Config::load();
    if let Ok(c) = &read {
        if c.protect && c.system_pac && c.relay_port > 0 {
            log_line("сторож: AIRoute закрылся без прощания, держу порт релея");
            let started = Instant::now();
            // returns early when a new backend asks for the port
            stand_in(c.relay_port, || started.elapsed() < GRACE);
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    // whoever holds the lock looks after the settings
    let Some(_alone) = instance_lock(Duration::ZERO) else { return };
    log_line("сторож: возвращаю системные настройки");
    let c = read.unwrap_or_default();
    for m in airoute_core::apply::suspend(&c) {
        log_line(&format!("сторож: {m}"));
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
