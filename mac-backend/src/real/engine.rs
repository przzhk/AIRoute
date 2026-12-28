//! View, pipeline, relay, link, background loops and shutdown (src-tauri: view, pipeline, relay_host,
//! link_host, background, lifecycle).

use super::guard::{self, StandIn};
use super::{load, log_line, log_message, App, RelayState};
use crate::protocol::Leave;
use crate::view::{build_state, routing_active, Facts};
use airoute_contract::{AppId, AppView, Applied, LatencyPoint, LinkEvent, LinkPhase, State, ToolView, ToolsView};
use airoute_core::apply::{apply_all, effective, suspend};
use airoute_core::config::Config;
use airoute_core::link::engine::{snapshot_of, Host, Link, Snapshot, View};
use airoute_core::link::{backoff, Targets, Timing};
use airoute_core::platform::{self, Signal, APPS};
use airoute_core::relay::{pick_port, relay_alive, switch_target, Relay};
use airoute_core::stats::Counters;
use airoute_core::tools::{self, Places, Tool};
use airoute_core::{integrations, lock};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const EVENTS: usize = 50;
const POINTS: usize = 120;
const POINT_EVERY: i64 = 5_000;

fn relay_error(relay: &RelayState, system_pac: bool, pac: bool) -> String {
    match relay {
        RelayState::Failed(e) => e.clone(),
        RelayState::Stopped => "Локальный релей AIRoute остановлен".into(),
        RelayState::Ready(_) if system_pac && !pac => "Не удалось подтвердить применение PAC в macOS".into(),
        RelayState::Ready(_) if !system_pac && pac => "macOS всё ещё использует PAC AIRoute".into(),
        _ => String::new(),
    }
}

fn tools_view(c: &Config) -> ToolsView {
    let places = Places::system();
    let view = |tool, connected: fn(u16) -> bool| {
        let installed = tools::find(tool, &places).is_some();
        ToolView { installed, connected: installed && connected(c.relay_port), running: tools::running(tool) }
    };
    ToolsView { claude_code: view(Tool::ClaudeCode, integrations::claude_connected), codex_cli: view(Tool::CodexCli, integrations::codex_connected) }
}

/// Which change of the system settings to make when another program touches them.
#[derive(Debug, PartialEq)]
enum Move {
    Nothing,
    Restore,
    Yield,
}

#[derive(Default)]
struct Defence {
    restored: Option<Instant>,
    yielded: bool,
}

impl Defence {
    const AGAIN: Duration = Duration::from_secs(60);

    /// The first loss is restored; a second one within a minute means a fight, and we give in.
    fn step(&mut self, displaced: bool, now: Instant) -> Move {
        if !displaced {
            self.yielded = false;
            Move::Nothing
        } else if self.yielded {
            Move::Nothing
        } else if self.restored.is_some_and(|at| now.duration_since(at) < Self::AGAIN) {
            self.yielded = true;
            Move::Yield
        } else {
            self.restored = Some(now);
            Move::Restore
        }
    }
}

struct LinkHost(Arc<App>);

impl Host for LinkHost {
    fn snapshot(&self) -> Option<Snapshot> {
        let ports = self.0.singbox_ports();
        load().map(|c| snapshot_of(&c, ports)).map_err(|e| log_line(&e)).ok()
    }

    fn programs_running(&self) -> bool {
        platform::ai_running()
    }

    fn switch(&self, from: &str, to: &str) -> bool {
        match Config::update(|c| Ok(switch_target(c, from, to))) {
            Ok((_, done)) => done,
            Err(e) => {
                log_line(&format!("не удалось сохранить переход на другой прокси: {e}"));
                false
            }
        }
    }

    fn revive(&self) {
        let app = self.0.clone();
        self.0.settings.post(move || {
            if let Ok(c) = load() {
                for message in app.sync_singbox(&c) {
                    log_line(&message);
                }
            }
        });
    }

    fn publish(&self, view: View) {
        let st = &self.0;
        if view.link.phase != LinkPhase::Off {
            *lock(&st.country) = view.country;
            *lock(&st.ip) = view.ip;
        }
        *lock(&st.link) = view.link;
        *lock(&st.frozen) = view.frozen;
        st.released.store(view.released, Ordering::SeqCst);
        let app = st.clone();
        st.settings.post(move || app.push_state());
    }

    fn event(&self, event: LinkEvent) {
        log_line(&format!("связь: {}", event.text));
        {
            let mut ring = lock(&self.0.events);
            ring.push_back(event.clone());
            while ring.len() > EVENTS {
                ring.pop_front();
            }
        }
        self.0.out.event("link_event", event);
    }

    fn notify(&self, title: &str, body: &str) {
        self.0.notify(title, body);
    }

    fn latency(&self, ms: Option<u64>) {
        let point = (chrono::Utc::now().timestamp_millis(), ms);
        if push_latency(&mut lock(&self.0.latency), point) {
            self.0.out.event("latency", point);
        }
    }
}

/// One point per 5 s; a failure replaces a success of the same step.
fn push_latency(ring: &mut VecDeque<LatencyPoint>, point: LatencyPoint) -> bool {
    let same_step = ring.back().is_some_and(|last| last.0 / POINT_EVERY == point.0 / POINT_EVERY);
    if same_step {
        if point.1.is_some() {
            return false;
        }
        ring.pop_back();
    }
    ring.push_back(point);
    while ring.len() > POINTS {
        ring.pop_front();
    }
    true
}

/// Notices that the relay task ended without being asked to.
struct Ended(Arc<App>, u16);

impl Drop for Ended {
    fn drop(&mut self) {
        let (app, port) = (self.0.clone(), self.1);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let _rt = app.rt.enter();
            if !app.listener_running() {
                app.relay_lost(port, "Локальный релей остановился".into());
            }
        });
    }
}

impl App {
    pub(super) fn stats(&self) -> airoute_contract::Stats {
        lock(&self.relay).as_ref().map_or_else(Default::default, |r| r.stats.snapshot())
    }

    pub(super) fn state_view(&self, c: &Config) -> State {
        let running = platform::running_apps();
        let relay = self.relay_state();
        let overridden = overridden(c.relay_port);
        // what the services say is not enough: with a VPN on top, traffic does not come here
        let pac = platform::pac_active(c.relay_port) && !overridden;
        let apps: Vec<AppView> =
            APPS.iter().map(|a| AppView { id: a.app_id(), name: a.name.into(), running: running.contains(a.id) }).collect();
        let facts = Facts {
            relay_alive: relay == RelayState::Ready(c.relay_port) && self.listener_running(),
            pac,
            relay_error: if overridden { VPN_OVERRIDES.into() } else { relay_error(&relay, c.system_pac, pac) },
            apply_errors: {
                let mut errors = lock(&self.apply_errors).clone();
                errors.extend(locked_secrets_error());
                errors.extend(overridden.then(|| VPN_OVERRIDES.to_string()));
                errors
            },
            apps,
            antigravity_installed: integrations::antigravity_installed(),
            // the login item belongs to the Mac app, which reports it through `set_option`
            autostart: c.autostart,
            revision: self.next_revision(),
            country: lock(&self.country).clone(),
            ip: lock(&self.ip).clone(),
            link: lock(&self.link).clone(),
            frozen: lock(&self.frozen).clone(),
            released: self.released.load(Ordering::SeqCst),
            tools: tools_view(c),
            stale: tools::stale::stale(),
        };
        build_state(c, facts, |on| self.track_on(on))
    }

    pub(super) fn publish_state(&self, c: &Config) -> State {
        if self.auto_check.swap(c.auto_check_min, Ordering::SeqCst) != c.auto_check_min {
            self.auto_check_changed.notify_one();
        }
        let state = self.state_view(c);
        self.out.event("state", &state);
        state
    }

    pub(super) fn push_state(&self) {
        let _guard = self.apply_guard();
        if let Ok(c) = load() {
            self.publish_state(&c);
        }
    }

    pub(super) fn active_now(&self, c: &Config) -> bool {
        routing_active(self.relay_ready(c.relay_port), platform::pac_active(c.relay_port), c.proxies.len())
    }

    pub(super) fn link(&self) -> Option<Link> {
        self.engine.get().cloned()
    }

    fn sync_singbox(&self, c: &Config) -> Vec<String> {
        match self.singbox_ports() {
            Some(ports) => self.singbox.sync(&c.proxies, &ports),
            None => vec![],
        }
    }

    fn keep_run_once(&self, c: &Config, applied: bool) {
        if let Err(e) = platform::keep_run_once(applied && !c.autostart) {
            log_line(&format!("запуск после перезагрузки: {e}"));
        }
    }

    fn post_apply(&self, c: &Config) -> Applied {
        self.protect.store(c.protect, Ordering::SeqCst);
        let ready = self.relay_ready(c.relay_port) || self.keep_routes(c);
        if let Some(link) = self.link() {
            link.refresh();
        }
        // before the settings change: from that moment something has to watch over them
        if effective(c, ready).system_pac {
            guard::keep(c.relay_port);
        }
        let mut errors = self.sync_singbox(c);
        errors.extend(apply_all(c, ready));
        self.keep_run_once(c, effective(c, ready).system_pac);
        for m in &errors {
            log_line(m);
        }
        *lock(&self.apply_errors) = if ready && !c.proxies.is_empty() { errors.clone() } else { Vec::new() };
        let state = self.publish_state(c);
        self.notice_stale(c.system_pac, &state.stale);
        Applied { state, msgs: vec![], errors }
    }

    pub(super) fn reconcile(&self) {
        let _guard = self.apply_guard();
        if self.stopped() {
            return;
        }
        match load() {
            Ok(c) => {
                let before = lock(&self.apply_errors).clone();
                self.post_apply(&c);
                let now = lock(&self.apply_errors).clone();
                if !now.is_empty() && before != now {
                    self.notify("AIRoute: подключено не всё", &now.join("\n"));
                }
            }
            Err(e) => {
                log_line(&e);
                if self.protect.load(Ordering::SeqCst) {
                    return;
                }
                for msg in suspend(&Config::default()) {
                    log_line(&msg);
                }
            }
        }
    }

    pub(super) fn commit(&self, f: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Applied, String> {
        let _guard = self.apply_guard();
        if self.stopped() {
            return Err("AIRoute завершает работу".into());
        }
        let (c, _) = Config::update(f).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
        Ok(self.post_apply(&c))
    }

    fn notice_stale(&self, on: bool, stale: &[AppId]) {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !on {
            SAID.store(false, Ordering::SeqCst);
        }
        if !on || stale.is_empty() || SAID.swap(true, Ordering::SeqCst) {
            return;
        }
        let name = |&app: &AppId| if app == AppId::ChatGpt { "ChatGPT и codex в терминале" } else { tools::name(app.into()) };
        let names = stale.iter().map(name).collect::<Vec<_>>().join(", ");
        let text = format!("Открыты раньше, чем AIRoute их подключил: {names}. До перезапуска они идут напрямую.");
        self.notify("AIRoute: перезапустите программы", &text);
    }

    fn proxy_changed(&self, defence: &mut Defence) {
        let _guard = self.apply_guard();
        if self.stopped() {
            return;
        }
        let Ok(c) = load() else { return };
        let ready = self.relay_ready(c.relay_port) || self.keep_routes(&c);
        if !effective(&c, ready).system_pac {
            return;
        }
        match platform::pac_pick_up(c.relay_port) {
            Ok(true) => {
                self.publish_state(&c);
            }
            Ok(false) => {}
            Err(e) => log_line(&format!("прокси нового подключения: {e}")),
        }
        match defence.step(c.protect && platform::pac_displaced(), Instant::now()) {
            Move::Nothing => {}
            Move::Restore => {
                log_line("настройки прокси macOS изменила другая программа: возвращаю");
                self.notify("AIRoute: настройки прокси изменили", "Другая программа сняла прокси AIRoute в macOS. Возвращаю его.");
                self.post_apply(&c);
            }
            Move::Yield => {
                log_line("настройки прокси macOS снова изменены: не возвращаю");
                self.notify(
                    "AIRoute: прокси в macOS снова сняли",
                    "Браузеры сейчас идут мимо AIRoute. Отключите программу, которая меняет прокси, затем выключите и включите AIRoute.",
                );
                self.publish_state(&c);
            }
        }
    }

    pub(super) fn start_relay_in_background(self: &Arc<Self>, preferred: u16) {
        let app = self.clone();
        std::thread::spawn(move || {
            let _rt = app.rt.enter();
            app.start_link();
            app.bring_up(preferred);
        });
    }

    fn start_link(self: &Arc<Self>) {
        let link = Link::new(Arc::new(LinkHost(self.clone())), guard::freezer(), Targets::default(), Timing::default());
        if self.engine.set(link.clone()).is_err() {
            return;
        }
        link.relay(Some("запускается".into()));
        link.refresh();
        let watched = link.clone();
        platform::watch_signals(move |signal| match signal {
            Signal::Network { up } => watched.network(up),
            Signal::Suspend => watched.suspend(),
            Signal::Resume => watched.resume(),
        });
        let watched = link.clone();
        self.singbox.set_on_exit(Arc::new(move |_| watched.suspect()));
        self.rt.spawn(link.run());
    }

    fn bring_up(self: &Arc<Self>, preferred: u16) {
        match self.start_relay(preferred) {
            Ok(port) => {
                log_line(&format!("релей 127.0.0.1:{port} готов"));
                self.reconcile();
            }
            Err(e) => {
                log_line(&format!("релей не запустился: {e}"));
                self.reconcile();
                if load().is_ok_and(|c| c.protect) && !self.stopped() {
                    let app = self.clone();
                    std::thread::spawn(move || {
                        let _rt = app.rt.enter();
                        app.restart_relay(preferred);
                    });
                }
                if !self.stopped() {
                    self.notify("AIRoute: прокси не работает", &format!("Не запустился локальный релей: {e}. Проверьте настройки сети."));
                }
            }
        }
    }

    fn start_relay(self: &Arc<Self>, preferred: u16) -> Result<u16, String> {
        {
            let _guard = self.apply_guard();
            if self.stopped() {
                return Err("AIRoute завершает работу".into());
            }
            self.set_relay_state(RelayState::Starting);
            self.free_port();
            guard::take_saved_port_back(preferred);
        }
        let result = self.listen(preferred).and_then(|port| self.wait_ready(port));
        let _guard = self.apply_guard();
        if let Some(link) = self.link() {
            link.relay(result.as_ref().err().cloned());
        }
        if self.stopped() {
            return Err("Запуск отменён".into());
        }
        match &result {
            Ok(port) => {
                guard::keep(*port);
                self.set_relay_state(RelayState::Ready(*port));
            }
            Err(e) => {
                self.stop_listener();
                self.set_relay_state(RelayState::Failed(e.clone()));
                self.hold_port(preferred);
                guard::keep(preferred);
            }
        }
        result
    }

    fn listen(self: &Arc<Self>, preferred: u16) -> Result<u16, String> {
        let (listener, port) = self.rt.block_on(pick_port(preferred))?;
        let _guard = self.apply_guard();
        if self.relay_state() != RelayState::Starting {
            return Err("Запуск отменён".into());
        }
        self.save_port(port, preferred).map_err(|e| format!("не удалось сохранить порт релея: {e}"))?;
        let relay = self.new_relay(port);
        *lock(&self.relay) = Some(relay.clone());
        let notice = Ended(self.clone(), port);
        *lock(&self.listener) = Some(self.rt.spawn(async move {
            let _notice = notice;
            relay.serve(listener).await;
        }));
        Ok(port)
    }

    fn save_port(&self, port: u16, preferred: u16) -> Result<(), String> {
        let save = || {
            Config::update(|c| {
                c.relay_port = port;
                Ok(())
            })
        };
        let Err(e) = save() else { return Ok(()) };
        if let Ok(Some(said)) = Config::recover() {
            log_line(&said);
            self.notify("AIRoute: настройки восстановлены", &said);
            return save().map(drop);
        }
        if port == preferred {
            log_line(&format!("порт релея не перезаписан: {e}"));
            return Ok(());
        }
        Err(e)
    }

    fn new_relay(self: &Arc<Self>, port: u16) -> Relay {
        let mut relay = Relay::new(port, Arc::new(log_message));
        let quit = self.quit.clone();
        relay.on_quit = Some(Arc::new(move || quit.notify_one()));
        if let Some(link) = self.link() {
            relay.gate = link.gate();
        }
        relay
    }

    fn wait_ready(&self, port: u16) -> Result<u16, String> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) && self.listener_running() {
            if relay_alive(port) && self.listener_running() {
                return Ok(port);
            }
            if matches!(self.relay_state(), RelayState::Failed(_) | RelayState::Stopped) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(format!("релей на порту {port} не ответил"))
    }

    fn hold_port(&self, preferred: u16) {
        let c = load().ok();
        let port = c.as_ref().map(|c| c.relay_port).filter(|&p| p > 0).unwrap_or(preferred);
        if port > 0 {
            *lock(&self.stand_in) = Some(StandIn::start(port, c.map(|c| c.token).unwrap_or_default()));
        }
    }

    fn free_port(&self) {
        let held = lock(&self.stand_in).take();
        drop(held);
    }

    fn stop_listener(&self) {
        self.free_port();
        if let Some(task) = lock(&self.listener).take() {
            task.abort();
        }
        *lock(&self.relay) = None;
    }

    fn relay_lost(self: &Arc<Self>, port: u16, why: String) {
        {
            let _guard = self.apply_guard();
            if self.relay_state() != RelayState::Ready(port) {
                return;
            }
            self.set_relay_state(RelayState::Failed(why.clone()));
            self.stop_listener();
            self.hold_port(port);
        }
        log_line(&why);
        if let Some(link) = self.link() {
            link.relay(Some(why));
        }
        self.reconcile();
        self.restart_relay(port);
    }

    fn restart_relay(self: &Arc<Self>, port: u16) {
        static RUNNING: AtomicBool = AtomicBool::new(false);
        if RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut attempt = 0;
        loop {
            attempt += 1;
            std::thread::sleep(backoff(attempt));
            {
                let _guard = self.apply_guard();
                if !matches!(self.relay_state(), RelayState::Failed(_)) {
                    RUNNING.store(false, Ordering::SeqCst);
                    return;
                }
            }
            match self.start_relay(port) {
                Ok(_) => {
                    RUNNING.store(false, Ordering::SeqCst);
                    self.reconcile();
                    return;
                }
                Err(e) => log_line(&format!("релей не удалось перезапустить: {e}")),
            }
            let protect = load().map(|c| c.protect).unwrap_or(true);
            if self.stopped() || !(protect || attempt < 3) {
                break;
            }
            if attempt == 3 {
                self.notify("AIRoute: ошибка релея", "Локальный релей не запускается, пробую снова. Сервисы ИИ пока закрыты.");
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        if self.stopped() {
            return;
        }
        self.reconcile();
        self.notify("AIRoute: ошибка релея", "Локальный релей не запустился. Проверьте настройки сети.");
    }

    pub(super) fn start_background(self: &Arc<Self>) {
        let app = self.clone();
        std::thread::spawn(move || {
            let _rt = app.rt.enter();
            app.watchdog();
        });
        let app = self.clone();
        let defence = Mutex::new(Defence::default());
        platform::watch_proxy_settings(move || {
            let _rt = app.rt.enter();
            app.proxy_changed(&mut lock(&defence));
        });
        self.rt.spawn(self.clone().stats_loop());
        self.rt.spawn(self.clone().autocheck_loop());
    }

    fn watchdog(self: &Arc<Self>) {
        let mut misses = 0;
        let mut last_pac = None;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let RelayState::Ready(port) = self.relay_state() else { continue };
            if !self.listener_running() {
                misses = 0;
                self.relay_lost(port, "Локальный релей остановился".into());
            } else if relay_alive(port) {
                {
                    let _guard = self.apply_guard();
                    if self.relay_state() == RelayState::Ready(port) {
                        guard::keep(port);
                    }
                }
                self.check_programs();
                let hidden = overridden(port);
                let pac = (platform::pac_active(port), hidden);
                if last_pac.replace(pac) != Some(pac) {
                    if hidden {
                        log_line(VPN_OVERRIDES);
                        self.notify("AIRoute не действует", VPN_OVERRIDES);
                    }
                    self.push_state();
                }
                misses = 0;
            } else {
                misses += 1;
                if misses >= 2 {
                    misses = 0;
                    self.relay_lost(port, format!("релей на порту {port} перестал отвечать"));
                }
            }
        }
    }

    async fn stats_loop(self: Arc<Self>) {
        let mut sent: Option<(Option<Arc<Counters>>, u64)> = None;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if self.stats_wanted.swap(false, Ordering::SeqCst) {
                sent = None;
            }
            let stats = lock(&self.relay).as_ref().map(|r| r.stats.clone());
            let revision = stats.as_ref().map_or(0, |s| s.revision());
            let unchanged = sent
                .as_ref()
                .is_some_and(|(of, r)| *r == revision && of.as_ref().map(Arc::as_ptr) == stats.as_ref().map(Arc::as_ptr));
            if !unchanged {
                sent = Some((stats.clone(), revision));
                self.out.event("stats", stats.map_or_else(Default::default, |s| s.snapshot()));
            }
        }
    }

    async fn autocheck_loop(self: Arc<Self>) {
        loop {
            let mins = load().map(|c| c.auto_check_min).unwrap_or(10);
            let period = Duration::from_secs(u64::from(mins.max(1)) * 60);
            let whole = tokio::time::timeout(period, self.auto_check_changed.notified()).await.is_err();
            if whole && mins > 0 {
                if let Some(link) = self.link() {
                    link.recheck();
                }
            }
        }
    }

    /// Shutdown (src-tauri `lifecycle::stop`). Returns what could not be restored.
    pub(super) fn stop(&self, why: Leave) -> Vec<String> {
        let _guard = self.apply_guard();
        if self.stopped() {
            return vec![];
        }
        self.set_relay_state(RelayState::Stopped);
        // first of all: whatever follows, nothing stays frozen
        guard::thaw();
        if let Some(link) = self.link() {
            link.stop();
        }
        let c = load().unwrap_or_else(|e| {
            log_line(&format!("при закрытии настройки не прочитаны: {e}"));
            let protect = self.protect.load(Ordering::SeqCst);
            Config { protect, system_pac: protect, ..Config::default() }
        });
        // as on Windows: a crash keeps routing closed whatever "protect" says, an update only with it on.
        // Either way the watchdog holds the port until the next start.
        let restore = match why {
            Leave::Quit => true,
            Leave::Update => !(c.protect && c.system_pac),
            Leave::Vanished => !c.system_pac,
        };
        let left = if restore {
            let left = suspend(&c);
            for m in &left {
                log_line(&format!("при закрытии: {m}"));
            }
            self.keep_run_once(&c, !left.is_empty());
            left
        } else {
            guard::keep(c.relay_port);
            vec![]
        };
        self.stop_listener();
        if restore && left.is_empty() {
            guard::dismiss();
        }
        self.singbox.stop_all();
        left
    }
}

const VPN_OVERRIDES: &str = "macOS пользуется не настройками прокси AIRoute (обычно их перекрывает VPN): трафик ИИ идёт мимо \
    AIRoute. Отключите VPN или прокси в нём.";

fn overridden(port: u16) -> bool {
    #[cfg(target_os = "macos")]
    {
        platform::pac_overridden(port)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = port;
        false
    }
}

/// The Keychain refused at the last read: passwords show as missing, but the saved ones are kept.
fn locked_secrets_error() -> Option<String> {
    (airoute_core::config::locked_secrets() > 0).then(|| {
        "Связка ключей не отдала сохранённые пароли прокси. Они не стёрты: разрешите AIRoute доступ и перезапустите её.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_replaces_the_point_of_the_same_step() {
        let mut ring = VecDeque::new();
        assert!(push_latency(&mut ring, (10_000, Some(80))));
        assert!(!push_latency(&mut ring, (11_000, Some(90))));
        assert!(push_latency(&mut ring, (12_000, None)));
        assert_eq!(ring, [(12_000, None)]);
    }

    #[test]
    fn a_second_loss_within_a_minute_is_not_fought() {
        let (mut defence, start) = (Defence::default(), Instant::now());
        assert_eq!(defence.step(true, start), Move::Restore);
        assert_eq!(defence.step(true, start + Duration::from_secs(5)), Move::Yield);
        assert_eq!(defence.step(true, start + Duration::from_secs(90)), Move::Nothing);
        assert_eq!(defence.step(false, start + Duration::from_secs(91)), Move::Nothing);
        assert_eq!(defence.step(true, start + Duration::from_secs(92)), Move::Restore);
    }
}
