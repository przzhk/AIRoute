//! Общее состояние программы и мелочи, которые нужны всем модулям.

use crate::queue::SettingsQueue;
use airoute_contract::LatencyPoint;
use airoute_core::config::Config;
use crate::pac_guard::StandIn;
use airoute_core::link::engine::Link;
use airoute_core::link::{FrozenView, LinkEvent, LinkView};
pub(crate) use airoute_core::lock;
use airoute_core::relay::Relay;
use airoute_core::singbox::{Ports, SingBox};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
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
    pub(crate) latency: Mutex<VecDeque<LatencyPoint>>,
    pub(crate) country: Mutex<String>,
    pub(crate) ip: Mutex<String>,
    pub(crate) link: Mutex<LinkView>,
    /// Сама связь: создаётся при запуске, до релея.
    pub(crate) engine: OnceLock<Link>,
    /// Была ли включена защита, когда настройки читались в последний раз: если они испортятся, программы
    /// не должны из-за этого пойти напрямую. Пока их ни разу не прочитали, считаем включённой.
    pub(crate) protect: AtomicBool,
    /// Что не подключилось или не вернулось при последнем применении настроек: для окна.
    pub(crate) apply_errors: Mutex<Vec<String>>,
    pub(crate) frozen: Mutex<Vec<FrozenView>>,
    /// Человек нажал «Разморозить»: не замораживаем снова, пока связь хотя бы раз не восстановится.
    pub(crate) released: AtomicBool,
    /// Последние события связи, новые в конце.
    pub(crate) events: Mutex<VecDeque<LinkEvent>>,
    pub(crate) settings: SettingsQueue,
    /// Работа остановлена ради установки обновления, а не потому, что программу закрывают.
    pub(crate) stopped_for_update: AtomicBool,
    /// Отдаёт PAC, пока релей не поднят.
    pub(crate) stand_in: Mutex<Option<StandIn>>,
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
            link: Mutex::new(LinkView::default()),
            engine: OnceLock::new(),
            protect: AtomicBool::new(true),
            apply_errors: Mutex::new(Vec::new()),
            frozen: Mutex::new(Vec::new()),
            released: AtomicBool::new(false),
            events: Mutex::new(VecDeque::new()),
            settings: SettingsQueue::start(),
            stopped_for_update: AtomicBool::new(false),
            stand_in: Mutex::new(None),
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

    /// Обновление не установилось: релей снова можно запускать. false — программа не останавливалась или её закрывает
    /// пользователь.
    pub(crate) fn resume_after_update(&self) -> bool {
        let ours = self.stopped_for_update.swap(false, Ordering::SeqCst);
        let mut state = lock(&self.relay_state);
        let resume = ours && *state == RelayState::Stopped;
        if resume {
            *state = RelayState::Starting;
        }
        resume
    }

    pub(crate) fn listener_running(&self) -> bool {
        lock(&self.listener).as_ref().is_some_and(|task| !task.inner().is_finished())
    }

    /// Релей не поднят: порт, на который могут смотреть настройки Windows, занимает замена. PAC может остаться или
    /// появиться снова (защиту включили уже после сбоя), поэтому без оглядки на настройки.
    pub(crate) fn hold_port(&self, port: u16, token: String) {
        if port > 0 {
            *lock(&self.stand_in) = Some(StandIn::start(port, token));
        }
    }

    /// Освободить порт для релея.
    pub(crate) fn free_port(&self) {
        let held = lock(&self.stand_in).take();
        drop(held);
    }

    /// Релей слушает этот порт и готов: только тогда систему можно направлять на него.
    pub(crate) fn relay_ready(&self, port: u16) -> bool {
        self.relay_state() == RelayState::Ready(port) && self.listener_running()
    }

    /// Оставить ли подключение программ, хотя релей не отвечает: с защитой их не возвращают на прямой путь, пока
    /// релей перезапускается. Кто берёт адрес из настроек, получает отказ порта; браузерам нужен ещё файл
    /// автонастройки на этом порту — без него они идут напрямую.
    pub(crate) fn keep_routes(&self, c: &Config) -> bool {
        c.protect && c.relay_port > 0 && matches!(self.relay_state(), RelayState::Starting | RelayState::Failed(_))
    }

    /// Локальные порты sing-box у работающего релея.
    pub(crate) fn singbox_ports(&self) -> Option<Ports> {
        lock(&self.relay).as_ref().map(|r| r.singbox_ports.clone())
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: установщик не запустился, а программа так и оставалась открытой, но остановленной.
    #[test]
    fn failed_update_brings_the_stopped_program_back() {
        let st = AppState::new(None);
        st.set_relay_state(RelayState::Stopped);
        st.stopped_for_update.store(true, Ordering::SeqCst);
        assert!(st.resume_after_update());
        assert_eq!(st.relay_state(), RelayState::Starting);
    }

    /// Ошибка загрузки до остановки и выход пользователя во время загрузки ничего не запускают заново.
    /// Релей перестал отвечать: с защитой PAC остаётся, без неё — снимается, как раньше.
    #[test]
    fn routes_stay_while_the_relay_is_down_only_with_protection() {
        let st = AppState::new(None);
        let c = Config { relay_port: 18765, protect: true, ..Config::default() };
        for state in [RelayState::Starting, RelayState::Failed("порт занят".into())] {
            st.set_relay_state(state);
            assert!(st.keep_routes(&c));
            assert!(!st.keep_routes(&Config { protect: false, ..c.clone() }));
        }
        for state in [RelayState::Ready(18765), RelayState::Stopped] {
            st.set_relay_state(state);
            assert!(!st.keep_routes(&c), "готовый релей и так подключён, остановленный — выход из программы");
        }
    }

    /// Было: пока релей не работал, порт никто не слушал, и браузер, не получив PAC, шёл напрямую.
    #[test]
    fn the_pac_is_served_while_the_relay_is_down() {
        use std::io::{Read, Write};
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let st = AppState::new(None);
        let ask = |request: &str| {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
            s.set_read_timeout(Some(std::time::Duration::from_secs(5))).ok()?;
            s.write_all(request.as_bytes()).ok()?;
            let mut reply = String::new();
            let _ = s.read_to_string(&mut reply);
            Some(reply)
        };
        st.hold_port(port, "secret".into());
        let started = std::time::Instant::now();
        while !airoute_core::relay::guard_serves(port) {
            assert!(started.elapsed() < std::time::Duration::from_secs(5), "замена не заняла порт");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(ask("GET /proxy.pac HTTP/1.1\r\n\r\n").is_some_and(|r| r.starts_with("HTTP/1.1 200") && r.contains("FindProxyForURL")));
        assert!(ask("CONNECT claude.ai:443 HTTP/1.1\r\n\r\n").is_some_and(|r| r.starts_with("HTTP/1.1 502 ")));
        st.free_port();
        std::net::TcpListener::bind(("127.0.0.1", port)).expect("порт свободен для релея");
    }

    /// Пока настройки ни разу не прочитаны, их нечитаемость не должна снимать подключение.
    #[test]
    fn protection_is_assumed_until_the_settings_are_read() {
        assert!(AppState::new(None).protect.load(Ordering::SeqCst));
    }

    #[test]
    fn failed_update_does_not_revive_a_program_that_is_closing() {
        let st = AppState::new(None);
        st.set_relay_state(RelayState::Ready(1));
        assert!(!st.resume_after_update());
        assert_eq!(st.relay_state(), RelayState::Ready(1));
        st.set_relay_state(RelayState::Stopped);
        assert!(!st.resume_after_update());
        assert!(st.stopped());
    }
}
