//! Состояние для окна и трея: что читается из системы и что из этого получается.

use crate::state::{apply_guard, lock, load, next_revision, track_on, AppState, RelayState};
use crate::{tray, updater};
use airoute_core::config::{self, Config, ProxyEntry};
use airoute_core::hosts::{Group, GROUPS, PRESETS};
use airoute_core::link::{FrozenView, LinkView};
use airoute_core::platform::{self, APPS};
use airoute_core::tools::{self, Places, Tool};
use airoute_core::integrations;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt as _;

#[derive(Clone, Serialize)]
pub(crate) struct ProxyView {
    id: String,
    name: String,
    scheme: String,
    display: String,
    active: bool,
    incomplete: bool,
}

#[derive(Clone, Serialize)]
pub(crate) struct AppView {
    id: &'static str,
    name: &'static str,
    running: bool,
    routed: bool,
}

/// Защита от выхода в сеть мимо прокси.
#[derive(Clone, Serialize)]
pub(crate) struct GuardView {
    protect: bool,
    freeze: bool,
    released: bool,
    frozen: Vec<FrozenView>,
}

/// Инструмент для терминала, который идёт вместе с программой.
#[derive(Clone, Copy, Default, Serialize)]
pub(crate) struct ToolView {
    pub(crate) installed: bool,
    pub(crate) connected: bool,
    pub(crate) running: bool,
}

#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ToolsView {
    pub(crate) claude_code: ToolView,
    pub(crate) codex_cli: ToolView,
}

/// Всё состояние окна. Ключи и типы читает app/src/ipc/types.ts.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StateView {
    proxies: Vec<ProxyView>,
    active: Option<String>,
    failover: bool,
    relay_port: u16,
    relay_alive: bool,
    relay_error: String,
    pub(crate) on: bool,
    // в этих трёх именах аббревиатура прописными, camelCase так не умеет
    #[serde(rename = "systemPAC")]
    system_pac: bool,
    #[serde(rename = "systemPACNow")]
    system_pac_now: bool,
    pub(crate) revision: u64,
    antigravity: bool,
    antigravity_installed: bool,
    env_vars: bool,
    autostart: bool,
    auto_check_min: u32,
    notify: bool,
    theme: String,
    /// Когда последний раз проверяли обновления (мс с 1970).
    last_update_check: Option<i64>,
    setup_done: bool,
    groups: &'static [Group],
    groups_on: BTreeMap<String, bool>,
    presets: &'static [Group],
    presets_on: BTreeMap<String, bool>,
    extra_domains: String,
    domains: Vec<String>,
    apps: Vec<AppView>,
    country: String,
    ip: String,
    version: &'static str,
    on_since: i64,
    config_dir: PathBuf,
    link: LinkView,
    guard: GuardView,
    tools: ToolsView,
}

/// Всё, что нужно для состояния окна помимо самой конфигурации.
pub(crate) struct StateFacts {
    pub(crate) relay: RelayState,
    pub(crate) listener_running: bool,
    pub(crate) pac: bool,
    pub(crate) running: HashSet<&'static str>,
    pub(crate) antigravity_installed: bool,
    pub(crate) autostart: bool,
    pub(crate) revision: u64,
    pub(crate) country: String,
    pub(crate) ip: String,
    pub(crate) config_dir: PathBuf,
    pub(crate) link: LinkView,
    pub(crate) frozen: Vec<FrozenView>,
    pub(crate) released: bool,
    pub(crate) tools: ToolsView,
    pub(crate) last_update_check: Option<i64>,
}

impl StateView {
    /// `on_since` получает «включён ли прокси» и отвечает, с какого момента.
    pub(crate) fn build(c: &Config, f: StateFacts, on_since: impl FnOnce(bool) -> i64) -> Self {
        let relay_alive = f.relay == RelayState::Ready(c.relay_port) && f.listener_running;
        let on = routing_active(relay_alive, f.pac, c.proxies.len());
        StateView {
            proxies: c.proxies.iter().map(|e| proxy_view(c, e)).collect(),
            active: c.active_proxy().map(|e| e.id.clone()),
            failover: c.failover,
            relay_port: c.relay_port,
            relay_alive,
            relay_error: relay_error(&f.relay, c.system_pac, f.pac),
            on,
            system_pac: c.system_pac,
            system_pac_now: f.pac,
            revision: f.revision,
            antigravity: c.antigravity,
            antigravity_installed: f.antigravity_installed,
            env_vars: c.env_vars,
            autostart: f.autostart,
            auto_check_min: c.auto_check_min,
            notify: c.notify,
            theme: c.theme.clone(),
            last_update_check: f.last_update_check,
            setup_done: c.setup_done,
            groups: GROUPS,
            groups_on: c.groups.clone(),
            presets: PRESETS,
            presets_on: c.presets.clone(),
            extra_domains: c.extra_domains.join("\n"),
            domains: c.domains(),
            apps: app_views(c, on, &f.running),
            country: f.country,
            ip: f.ip,
            version: env!("CARGO_PKG_VERSION"),
            on_since: on_since(on),
            config_dir: f.config_dir,
            link: f.link,
            guard: GuardView { protect: c.protect, freeze: c.freeze, released: f.released, frozen: f.frozen },
            tools: f.tools,
        }
    }
}

/// Claude Code и Codex CLI: стоят ли, прописан ли им релей, запущены ли.
fn tools_view(c: &Config) -> ToolsView {
    let places = Places::system();
    let view = |tool, connected: fn(u16) -> bool| {
        let installed = tools::find(tool, &places).is_some();
        ToolView { installed, connected: installed && connected(c.relay_port), running: tools::running(tool) }
    };
    ToolsView { claude_code: view(Tool::ClaudeCode, integrations::claude_connected), codex_cli: view(Tool::CodexCli, integrations::codex_connected) }
}

/// Название прокси в окне и в трее: заданное пользователем или адрес.
pub(crate) fn proxy_label(e: &ProxyEntry) -> String {
    if e.name.is_empty() {
        e.proxy.display()
    } else {
        e.name.clone()
    }
}

fn proxy_view(c: &Config, e: &ProxyEntry) -> ProxyView {
    ProxyView {
        id: e.id.clone(),
        name: proxy_label(e),
        scheme: e.proxy.scheme.clone(),
        display: e.proxy.display(),
        active: c.active_proxy().is_some_and(|a| a.id == e.id),
        incomplete: e.proxy.incomplete(),
    }
}

/// Какой набор адресов отвечает за программу и где он лежит: среди готовых наборов (true) или основных.
pub(crate) fn app_group(id: &str) -> (&'static str, bool) {
    match id {
        "claude" => ("claude", false),
        "chatgpt" => ("openai", false),
        "antigravity" => ("antigravity", false),
        "cursor" => ("cursor", true),
        _ => ("", false),
    }
}

fn app_views(c: &Config, on: bool, running: &HashSet<&'static str>) -> Vec<AppView> {
    APPS.iter()
        .map(|a| {
            let (group, preset) = app_group(a.id);
            let enabled = if preset { &c.presets } else { &c.groups };
            AppView { id: a.id, name: a.name, running: running.contains(a.id), routed: on && enabled.get(group) == Some(&true) }
        })
        .collect()
}

fn relay_error(relay: &RelayState, system_pac: bool, pac: bool) -> String {
    match relay {
        RelayState::Failed(e) => e.clone(),
        RelayState::Stopped => "Локальный релей AIRoute остановлен".into(),
        RelayState::Ready(_) if system_pac && !pac => "Не удалось подтвердить применение PAC в Windows".into(),
        RelayState::Ready(_) if !system_pac && pac => "Windows всё ещё использует PAC AIRoute".into(),
        _ => String::new(),
    }
}

fn routing_active(ready: bool, pac: bool, proxies: usize) -> bool {
    ready && pac && proxies > 0
}

/// Идёт ли сейчас трафик программ через прокси.
pub(crate) fn active_now(app: &AppHandle, c: &Config) -> bool {
    routing_active(app.state::<AppState>().relay_ready(c.relay_port), platform::pac_active(c.relay_port), c.proxies.len())
}

/// Состояние окна по настройкам и тому, что сейчас в системе. Только под apply_guard: вместе с состоянием берётся его номер.
pub(crate) fn state_view(app: &AppHandle, c: &Config) -> StateView {
    let st = app.state::<AppState>();
    let facts = StateFacts {
        relay: st.relay_state(),
        listener_running: st.listener_running(),
        pac: platform::pac_active(c.relay_port),
        running: platform::running_apps(),
        antigravity_installed: integrations::antigravity_installed(),
        autostart: app.autolaunch().is_enabled().unwrap_or(c.autostart),
        revision: next_revision(),
        country: lock(&st.country).clone(),
        ip: lock(&st.ip).clone(),
        config_dir: config::app_dir(),
        link: lock(&st.link).clone(),
        frozen: lock(&st.frozen).clone(),
        released: st.released.load(Ordering::SeqCst),
        tools: tools_view(c),
        last_update_check: updater::last_check(),
    };
    StateView::build(c, facts, track_on)
}

/// Отдать свежее состояние окну и трею. Только под apply_guard.
pub(crate) fn publish_state(app: &AppHandle, c: &Config) -> StateView {
    let s = state_view(app, c);
    let _ = app.emit("state", &s);
    tray::post(app, tray::tray_model(c, s.on, s.link.phase, !s.guard.frozen.is_empty()), s.revision);
    s
}

/// Перечитать настройки и отдать состояние: после событий, которые сами настройки не меняют.
pub(crate) fn push_state(app: &AppHandle) {
    let _guard = apply_guard();
    if let Ok(c) = load() {
        publish_state(app, &c);
    }
}

/// То же из асинхронной задачи: эти потоки обслуживают и релей, занимать их ожиданием нельзя.
pub(crate) async fn push_state_off_worker(app: &AppHandle) {
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || push_state(&app)).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_core::link::LinkPhase;
    use airoute_core::proxy::Proxy;
    use serde_json::{json, Value};

    fn proxy(id: &str, name: &str, host: &str) -> ProxyEntry {
        ProxyEntry { id: id.into(), name: name.into(), proxy: Proxy { scheme: "http".into(), host: host.into(), port: 80, user: String::new(), pass: String::new() } }
    }

    fn facts() -> StateFacts {
        StateFacts {
            relay: RelayState::Ready(18765),
            listener_running: true,
            pac: true,
            running: ["claude", "cursor"].into(),
            antigravity_installed: false,
            autostart: true,
            revision: 7,
            country: "DE".into(),
            ip: "1.2.3.4".into(),
            config_dir: "C:/x/AIRoute".into(),
            link: LinkView { phase: LinkPhase::Reconnecting, since: 5, reason: "нет ответа".into(), attempt: 2, next_try_at: Some(9), on_backup: false },
            frozen: vec![FrozenView { id: "claude".into(), name: "Claude".into(), processes: 3, since: 6 }],
            released: false,
            tools: ToolsView { claude_code: ToolView { installed: true, connected: true, running: false }, ..Default::default() },
            last_update_check: Some(4),
        }
    }

    fn state_of(c: &Config, f: StateFacts) -> Value {
        serde_json::to_value(StateView::build(c, f, |on| if on { 1000 } else { 0 })).unwrap()
    }

    fn sample() -> Config {
        let mut c = Config { relay_port: 18765, system_pac: true, extra_domains: vec!["a.com".into(), "b.org".into()], ..Config::default() };
        c.proxies = vec![proxy("p1", "Мой", "10.0.0.1"), proxy("p2", "", "10.0.0.2")];
        c.active = "p2".into();
        c.presets.insert("cursor".into(), true);
        c.groups.insert("openai".into(), false);
        c
    }

    /// Окно читает именно эти ключи и типы (app/src/ipc/types.ts).
    #[test]
    fn state_json_is_exactly_what_the_ui_reads() {
        let c = sample();
        let display = |i: usize| c.proxies[i].proxy.display();
        let mut expected = json!({
            "proxies": [
                {"id": "p1", "name": "Мой", "scheme": "http", "display": display(0), "active": false, "incomplete": false},
                {"id": "p2", "name": display(1), "scheme": "http", "display": display(1), "active": true, "incomplete": false},
            ],
            "active": "p2",
            "failover": true,
            "relayPort": 18765,
            "relayAlive": true,
            "relayError": "",
            "on": true,
            "systemPAC": true,
            "systemPACNow": true,
            "revision": 7,
            "antigravity": false,
            "antigravityInstalled": false,
            "envVars": false,
            "autostart": true,
            "autoCheckMin": 10,
            "notify": true,
            "theme": "system",
            "lastUpdateCheck": 4,
            "setupDone": false,
            "groups": GROUPS,
            "groupsOn": {"antigravity": true, "claude": true, "openai": false, "other": true},
            "presets": PRESETS,
            "presetsOn": {"cursor": true},
            "extraDomains": "a.com\nb.org",
            "domains": c.domains(),
            "apps": [
                {"id": "claude", "name": "Claude", "running": true, "routed": true},
                {"id": "chatgpt", "name": "ChatGPT", "running": false, "routed": false},
                {"id": "antigravity", "name": "Antigravity", "running": false, "routed": true},
                {"id": "cursor", "name": "Grok Build", "running": true, "routed": true},
            ],
            "country": "DE",
            "ip": "1.2.3.4",
            "version": env!("CARGO_PKG_VERSION"),
            "onSince": 1000,
            "configDir": "C:/x/AIRoute",
        });
        // отдельно: одному json! столько ключей не осилить
        expected["link"] = json!({"phase": "reconnecting", "since": 5, "reason": "нет ответа", "attempt": 2, "nextTryAt": 9, "onBackup": false});
        expected["guard"] = json!({"protect": true, "freeze": true, "released": false,
                "frozen": [{"id": "claude", "name": "Claude", "processes": 3, "since": 6}]});
        expected["tools"] = json!({"claudeCode": {"installed": true, "connected": true, "running": false},
                "codexCli": {"installed": false, "connected": false, "running": false}});
        assert_eq!(state_of(&c, facts()), expected);
    }

    #[test]
    fn answer_to_a_change_is_state_and_messages() {
        let c = sample();
        let applied = crate::pipeline::Applied { state: StateView::build(&c, facts(), |_| 1000), msgs: vec!["Прокси удалён.".into()] };
        assert_eq!(serde_json::to_value(applied).unwrap(), json!({"state": state_of(&c, facts()), "msgs": ["Прокси удалён."]}));
    }

    #[test]
    fn state_without_proxies_is_off_and_has_null_active() {
        let c = Config { relay_port: 18765, ..Config::default() };
        let v = state_of(&c, StateFacts { pac: false, ..facts() });
        assert_eq!(v["active"], Value::Null);
        assert_eq!(v["proxies"], json!([]));
        assert_eq!((&v["on"], &v["onSince"], &v["relayAlive"]), (&json!(false), &json!(0), &json!(true)));
        assert!(v["apps"].as_array().unwrap().iter().all(|a| a["routed"] == json!(false)));
    }

    #[test]
    fn relay_is_alive_only_on_saved_port_with_live_listener() {
        let c = sample();
        for f in [StateFacts { listener_running: false, ..facts() }, StateFacts { relay: RelayState::Ready(1), ..facts() }, StateFacts { relay: RelayState::Starting, ..facts() }] {
            let v = state_of(&c, f);
            assert_eq!((&v["relayAlive"], &v["on"]), (&json!(false), &json!(false)));
        }
    }

    #[test]
    fn relay_error_texts() {
        assert_eq!(relay_error(&RelayState::Failed("порт занят".into()), true, true), "порт занят");
        assert_eq!(relay_error(&RelayState::Stopped, false, false), "Локальный релей AIRoute остановлен");
        assert_eq!(relay_error(&RelayState::Ready(1), true, false), "Не удалось подтвердить применение PAC в Windows");
        assert_eq!(relay_error(&RelayState::Ready(1), false, true), "Windows всё ещё использует PAC AIRoute");
        for (s, sp, pac) in [(RelayState::Ready(1), true, true), (RelayState::Ready(1), false, false), (RelayState::Starting, true, false)] {
            assert_eq!(relay_error(&s, sp, pac), "");
        }
    }

    #[test]
    fn routing_requires_live_listener_applied_pac_and_proxy() {
        assert!(routing_active(true, true, 1));
        assert!(!routing_active(false, true, 1));
        assert!(!routing_active(true, false, 1));
        assert!(!routing_active(true, true, 0));
    }
}
