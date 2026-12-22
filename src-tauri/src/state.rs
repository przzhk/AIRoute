//! Общее состояние программы и мелочи, которые нужны всем модулям.

use crate::queue::SettingsQueue;
use airoute_core::config::Config;
use airoute_core::relay::Relay;
use airoute_core::singbox::{Ports, SingBox};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::AppHandle;
use tauri_plugin_notification::NotificationExt;

/// Состояние локального релея. Интеграции включаются только в состоянии Ready.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RelayState {
    Starting,
    Ready(u16),
    Failed(String),
    Stopped,
}

// Общая очередь применения и публикации настроек. Сетевые проверки выполняются вне блокировки.
static APPLY: Mutex<()> = Mutex::new(());
static REVISION: AtomicU64 = AtomicU64::new(1);
/// С какого момента прокси для программ включён (мс с 1970), 0 — выключен.
static ON_SINCE: AtomicI64 = AtomicI64::new(0);

/// Замок, который переживает панику в другом потоке: одна ошибка не должна останавливать всю программу.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn apply_guard() -> MutexGuard<'static, ()> {
    lock(&APPLY)
}

/// Номер состояния: окно отбрасывает более старые. Брать только под apply_guard, вместе с чтением самого состояния.
pub(crate) fn next_revision() -> u64 {
    REVISION.fetch_add(1, Ordering::Relaxed)
}

/// Отмечает, включён ли прокси, и отвечает, с какого момента.
pub(crate) fn track_on(on: bool) -> i64 {
    if on {
        let _ = ON_SINCE.compare_exchange(0, chrono::Utc::now().timestamp_millis(), Ordering::SeqCst, Ordering::SeqCst);
    } else {
        ON_SINCE.store(0, Ordering::SeqCst);
    }
    ON_SINCE.load(Ordering::SeqCst)
}

pub(crate) struct AppState {
    pub(crate) relay: Mutex<Option<Relay>>,
    pub(crate) relay_state: Mutex<RelayState>,
    pub(crate) listener: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub(crate) singbox: SingBox,
    /// Последние измерения задержки: время и миллисекунды (None — не ответил).
    pub(crate) latency: Mutex<VecDeque<(i64, Option<u64>)>>,
    pub(crate) country: Mutex<String>,
    pub(crate) ip: Mutex<String>,
    pub(crate) settings: SettingsQueue,
}

impl AppState {
    pub(crate) fn new(singbox: Option<PathBuf>) -> Self {
        AppState {
            relay: Mutex::new(None),
            relay_state: Mutex::new(RelayState::Starting),
            listener: Mutex::new(None),
            singbox: SingBox::new(singbox),
            latency: Mutex::new(VecDeque::new()),
            country: Mutex::new(String::new()),
            ip: Mutex::new(String::new()),
            settings: SettingsQueue::start(),
        }
    }

    pub(crate) fn relay_state(&self) -> RelayState {
        lock(&self.relay_state).clone()
    }

    pub(crate) fn set_relay_state(&self, state: RelayState) {
        *lock(&self.relay_state) = state;
    }

    /// Программа уже закрывается: настройки не трогаем и ни о чём не сообщаем.
    pub(crate) fn stopped(&self) -> bool {
        self.relay_state() == RelayState::Stopped
    }

    pub(crate) fn listener_running(&self) -> bool {
        lock(&self.listener).as_ref().is_some_and(|task| !task.inner().is_finished())
    }

    /// Релей слушает этот порт и готов: только тогда систему можно направлять на него.
    pub(crate) fn relay_ready(&self, port: u16) -> bool {
        self.relay_state() == RelayState::Ready(port) && self.listener_running()
    }

    /// Локальные порты sing-box у работающего релея.
    pub(crate) fn vless_ports(&self) -> Option<Ports> {
        lock(&self.relay).as_ref().map(|r| r.vless_ports.clone())
    }
}

pub(crate) fn load() -> Result<Config, String> {
    let mut c = Config::load()?;
    c.ensure_token();
    Ok(c)
}

pub(crate) fn notify(app: &AppHandle, title: &str, body: &str) {
    if load().map(|c| c.notify).unwrap_or(true) {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}
