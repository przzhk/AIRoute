//! What keeps the proxy settings from pointing at a dead relay, and what holds AI programs frozen.
//!
//! * `StandIn` (src-tauri/src/pac_guard.rs): inside the backend, holds the port while the relay is down.
//! * The guard process (airoute_core::freeze), this same executable run with `--serve <pid>`, in its own process
//!   group. It is the only watchdog: it freezes on request, thaws when the backend dies, goes silent or says
//!   goodbye, and keeps a `--deadman` child that resumes frozen programs if the guard itself dies.
//!   If the backend dies without saying goodbye (crash, SIGKILL, forUpdate, UI gone) while routing is on, the
//!   guard holds the relay port and refuses AI addresses, with no time limit, until a new backend takes the port
//!   or `release` is run (as on Windows). A logout or restart gives the settings back.
//!   With routing off it only puts the settings in order. It never relaunches anything: that is the app's job.

use super::{load, lock_file, log_line, owner, RELEASED};
use airoute_contract::{AppId, OptionName};
use airoute_core::config::Config;
use airoute_core::freeze::rules::Rules;
use airoute_core::link::{Freeze, FrozenView};
use airoute_core::lock;
use airoute_core::platform::APPS;
use airoute_core::relay::{guard_serves, request_quit, stand_in};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Where programs are installed is looked up again no more often than this.
const RULES_AGE: Duration = Duration::from_secs(60);
/// How long nothing is frozen after the user asked to log out: a stopped app cannot answer the quit request.
/// A cancelled logout sends no notice, so freezing resumes by itself.
const SESSION_PAUSE: Duration = Duration::from_secs(120);

fn own_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

#[cfg(target_os = "macos")]
mod platform_guard {
    use super::*;
    use airoute_core::freeze::{system_rules, GuardClient, GuardFreezer, GuardHost};

    static CLIENT: OnceLock<Arc<GuardClient>> = OnceLock::new();

    fn client() -> Arc<GuardClient> {
        CLIENT.get_or_init(|| Arc::new(GuardClient::new(own_exe(), Vec::new()))).clone()
    }

    /// Starts the guard unless it already runs, and tells it the relay port (it may find the config unreadable).
    pub fn keep(port: u16) {
        static FAILED: AtomicBool = AtomicBool::new(false);
        if port == 0 {
            return;
        }
        client().set_port(port);
        let started = client().keep();
        if let Err(e) = &started {
            if !FAILED.load(Ordering::SeqCst) {
                log_line(&format!("сторож не запустился: {e}"));
            }
        }
        FAILED.store(started.is_err(), Ordering::SeqCst);
    }

    /// The settings are back where they were: the guard thaws everything and leaves.
    pub fn dismiss() {
        if let Some(client) = CLIENT.get() {
            client.dismiss();
        }
    }

    pub fn thaw() -> usize {
        CLIENT.get().map_or(0, |client| client.thaw())
    }

    pub(super) fn inner_freezer() -> Box<dyn Freeze> {
        Box::new(GuardFreezer::new(client(), wanted_rules, log_line))
    }

    /// Rules for the programs whose traffic is routed: one switched off bypasses the proxy by the user's choice.
    fn wanted_rules() -> Rules {
        static BUILT: Mutex<Option<(Instant, Vec<&'static str>, Rules)>> = Mutex::new(None);
        let c = load().unwrap_or_default();
        let ids: Vec<&'static str> = APPS.iter().filter(|a| routed(&c, a.app_id())).map(|a| a.id).collect();
        let mut built = lock(&BUILT);
        match built.as_ref() {
            Some((at, of, rules)) if *of == ids && at.elapsed() < RULES_AGE => rules.clone(),
            _ => {
                let own_dir = own_exe().parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let rules = system_rules(&ids, vec![own_dir]);
                *built = Some((Instant::now(), ids, rules.clone()));
                rules
            }
        }
    }

    fn routed(c: &Config, app: AppId) -> bool {
        let (sets, set) = match app.route() {
            OptionName::Group(id) => (&c.groups, id),
            OptionName::Preset(id) => (&c.presets, id),
            _ => return false,
        };
        sets.get(&set) == Some(&true)
    }

    /// The guard process (`--serve`, `--deadman`). Call before any thread exists: it sets the signal mask.
    pub fn serve() {
        // the backend that started us, and still holds the lock
        let _ = PARENT.set(owner());
        airoute_core::freeze::run_guard_with(GuardHost { gone, terminated });
    }

    static PARENT: OnceLock<String> = OnceLock::new();
    /// One restore at a time: a signal may arrive while `gone` is restoring.
    static RESTORING: Mutex<()> = Mutex::new(());

    /// The backend died without a goodbye. `told` is the relay port as it named it.
    fn gone(told: u16) {
        let parent = PARENT.get().cloned().unwrap_or_default();
        let read = Config::load();
        // "protect" does not matter here; settings that cannot be read are taken as routed: better closed than open
        let (hold, port) = match &read {
            Ok(c) => (c.system_pac, if told > 0 { told } else { c.relay_port }),
            Err(_) => (true, told),
        };
        if hold && port > 0 {
            log_line("сторож: AIRoute закрылся без прощания, держу порт релея до следующего запуска");
            while owner() == parent {
                // returns when a new backend asks for the port, after `release`, or if the port cannot be had
                stand_in(port, || !owner().starts_with(RELEASED));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        restore();
    }

    /// A logout or restart. With the backend alive the lock is taken and it restores the settings itself.
    fn terminated() {
        restore();
    }

    fn restore() {
        let _one = lock(&RESTORING);
        // a later backend or `release` has taken the settings over, or is just doing so
        let Some(_alone) = lock_file(Duration::ZERO) else { return };
        if PARENT.get().is_none_or(|parent| owner() != *parent) {
            return;
        }
        log_line("сторож: возвращаю системные настройки");
        let left = airoute_core::apply::suspend(&Config::load().unwrap_or_default());
        for m in &left {
            log_line(&format!("сторож: {m}"));
        }
        if left.is_empty() {
            let _ = airoute_core::platform::keep_run_once(false);
        }
    }
}

/// Other unix systems are not shipped; they only have to compile.
#[cfg(not(target_os = "macos"))]
mod platform_guard {
    use super::*;
    pub fn keep(_port: u16) {}
    pub fn dismiss() {}
    pub fn thaw() -> usize {
        0
    }
    pub(super) fn inner_freezer() -> Box<dyn Freeze> {
        Box::new(Nothing)
    }
    struct Nothing;
    impl Freeze for Nothing {
        fn freeze(&self) -> Vec<FrozenView> {
            Vec::new()
        }
        fn thaw(&self) -> usize {
            0
        }
    }
    pub fn serve() {}
}

pub use platform_guard::{dismiss, keep, serve, thaw};

static PAUSED: Mutex<Option<Instant>> = Mutex::new(None);

struct Freezer(Box<dyn Freeze>);

impl Freeze for Freezer {
    fn freeze(&self) -> Vec<FrozenView> {
        // held across the request, so `session_ending` cannot be overtaken by a freeze in flight
        let paused = lock(&PAUSED);
        if paused.is_some_and(|since| since.elapsed() < SESSION_PAUSE) {
            return Vec::new();
        }
        self.0.freeze()
    }
    fn thaw(&self) -> usize {
        self.0.thaw()
    }
}

/// The freezing side of the link (airoute_core::link).
pub fn freezer() -> Arc<dyn Freeze> {
    Arc::new(Freezer(platform_guard::inner_freezer()))
}

/// The user is logging out, restarting or shutting down: thaw now and freeze nothing for a while.
pub fn session_ending() -> usize {
    let mut paused = lock(&PAUSED);
    *paused = Some(Instant::now());
    thaw()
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
