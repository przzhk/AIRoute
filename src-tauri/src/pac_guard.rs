//! Сторож: `airoute-guard.exe` рядом с программой (airoute_core::freeze). Пока программа работает, он по её просьбе
//! замораживает программы ИИ; если она пропала (сбой, «Снять задачу»), отпускает их, отдаёт PAC вместо неё и после
//! сбоя запускает её снова. Здесь — один на программу клиент и то, что с ним делают при запуске и выходе.

use crate::diag::{log_line, startup_log};
use crate::state::{load, lock};
use airoute_contract::{AppId, OptionName};
use airoute_core::config::Config;
use airoute_core::freeze::rules::Rules;
use airoute_core::freeze::system_rules;
use airoute_core::link::Freeze;
use airoute_core::platform::APPS;
use airoute_core::relay::{guard_serves, request_quit, stand_in};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EXE: &str = "airoute-guard.exe";
/// Где стоят программы, перечитывается не чаще: обнаружение читает реестр и пакеты Store.
const RULES_AGE: Duration = Duration::from_secs(60);

fn own_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default()
}

#[cfg(windows)]
fn guard() -> Arc<airoute_core::freeze::GuardClient> {
    use std::sync::OnceLock;
    static GUARD: OnceLock<Arc<airoute_core::freeze::GuardClient>> = OnceLock::new();
    // после сбоя программу вернут в трей, без окна
    GUARD.get_or_init(|| Arc::new(airoute_core::freeze::GuardClient::new(own_dir().join(EXE), vec!["--hidden".into()]))).clone()
}

/// Запускает сторожа, если он ещё не работает, и называет ему порт релея.
pub(crate) fn keep(port: u16) {
    /// О неудаче сказано: сторож релея пробует снова каждые пять секунд.
    static FAILED: Mutex<bool> = Mutex::new(false);
    #[cfg(windows)]
    let started = {
        guard().set_port(port);
        guard().keep()
    };
    #[cfg(not(windows))]
    let started: Result<(), String> = {
        let _ = port;
        Ok(())
    };
    let mut failed = lock(&FAILED);
    if let Err(e) = &started {
        if !*failed {
            log_line(&format!("сторож автонастройки: {e}"));
        }
    }
    *failed = started.is_err();
    // правила нужны будут сразу, например перед сном: собираем заранее
    std::thread::spawn(|| drop(wanted_rules()));
}

/// Отпустить замороженное, не дожидаясь остального выхода.
pub(crate) fn thaw() {
    #[cfg(windows)]
    guard().thaw();
}

/// Программа закрывается штатно, настройки уже возвращены: сторож всё отпускает и уходит, его exe не должен мешать
/// установщику. Если вернуть PAC не удалось, сторож останется и будет его отдавать.
pub(crate) fn dismiss() {
    #[cfg(windows)]
    guard().dismiss();
}

/// Для удаления: оставшиеся сторожа уходят сами, а не успевшие завершаются — их exe иначе не удалить.
pub(crate) fn wait_gone(wait: Duration) {
    airoute_core::platform::wait_copies(&own_dir().join(EXE), wait);
}

/// Заморозка для связи (airoute_core::link).
pub(crate) fn freezer() -> Arc<dyn Freeze> {
    #[cfg(windows)]
    {
        Arc::new(airoute_core::freeze::WindowsFreezer::new(guard(), wanted_rules, log_line))
    }
    #[cfg(not(windows))]
    {
        unimplemented!("AIRoute — программа для Windows")
    }
}

/// Замораживаются только программы, включённые в настройках: выключенная ходит мимо прокси по воле человека.
fn wanted_ids() -> Vec<&'static str> {
    let c = load().unwrap_or_default();
    APPS.iter().filter(|a| routed(&c, a.app_id())).map(|a| a.id).collect()
}

/// Включён ли набор адресов, который отвечает за маршрут программы.
fn routed(c: &Config, app: AppId) -> bool {
    let (sets, set) = match app.route() {
        OptionName::Group(id) => (&c.groups, id),
        OptionName::Preset(id) => (&c.presets, id),
        _ => return false,
    };
    sets.get(&set) == Some(&true)
}

/// Правила для включённых программ. Настоящие — только в выпускной сборке (см. `system_rules`).
fn wanted_rules() -> Rules {
    type Built = (Instant, Vec<&'static str>, Rules);
    static BUILT: Mutex<Option<Built>> = Mutex::new(None);
    let ids = wanted_ids();
    let mut built = lock(&BUILT);
    match built.as_ref() {
        Some((at, of, rules)) if *of == ids && at.elapsed() < RULES_AGE => rules.clone(),
        _ => {
            let rules = system_rules(&ids, vec![own_dir().to_string_lossy().into_owned()]);
            *built = Some((Instant::now(), ids, rules.clone()));
            rules
        }
    }
}

/// Замена релея внутри самой программы — та же, что у сторожа: пока релей не поднят, а Windows смотрит на его порт,
/// PAC кто-то должен отдавать, иначе браузеры идут напрямую. Пока значение живо, порт занят.
pub(crate) struct StandIn {
    wanted: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    port: u16,
    token: String,
}

impl StandIn {
    pub(crate) fn start(port: u16, token: String) -> StandIn {
        let wanted = Arc::new(AtomicBool::new(true));
        let still = wanted.clone();
        let thread = std::thread::spawn(move || {
            // снова, если замену попросил уйти кто-то другой (деинсталлятор) или порт долго был занят
            while still.load(Ordering::SeqCst) {
                stand_in(port, || still.load(Ordering::SeqCst));
            }
        });
        StandIn { wanted, thread: Some(thread), port, token }
    }
}

impl Drop for StandIn {
    /// Возвращается, когда порт уже свободен для релея.
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::SeqCst);
        // без просьбы замена замечает это только раз в секунду
        if guard_serves(self.port) {
            request_quit(self.port, &self.token);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Просит сторожа, оставшегося после сбоя, вернуть порт: у программ в настройках записан именно он.
pub(crate) fn take_port_back(port: u16, token: &str) {
    if port > 0 && !port_free(port) && guard_serves(port) && request_quit(port, token) {
        startup_log("сторож вернул порт релея");
        wait_port(port);
    }
}

fn port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Ждёт, пока прежний слушатель отпустит порт.
pub(crate) fn wait_port(port: u16) {
    let started = Instant::now();
    while port > 0 && !port_free(port) && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
}
