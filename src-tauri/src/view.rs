//! Состояние для окна и трея: что читается из системы и что из этого получается.

use crate::state::{apply_guard, lock, load, next_revision, track_on, AppState, RelayState};
use crate::{background, pac_guard, tray, updater};
use airoute_contract::{AppId, AppView, Group, GuardView, ProxyView, ServerView, State, Theme, ToolView, ToolsView};
use airoute_core::config::{Config, ProxyEntry, ServerRecord};
use airoute_core::hosts::{self, GROUPS, PRESETS};
use airoute_core::link::{FrozenView, LinkView};
use airoute_core::platform::{self, APPS};
use airoute_core::tools::{self, Places, Tool};
use airoute_core::integrations;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt as _;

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
    pub(crate) link: LinkView,
    pub(crate) frozen: Vec<FrozenView>,
    pub(crate) released: bool,
    pub(crate) tools: ToolsView,
    pub(crate) last_update_check: Option<i64>,
    pub(crate) stale: Vec<AppId>,
}

/// `on_since` получает «включён ли прокси» и отвечает, с какого момента.
fn build_state(c: &Config, f: StateFacts, on_since: impl FnOnce(bool) -> i64) -> State {
    let relay_alive = f.relay == RelayState::Ready(c.relay_port) && f.listener_running;
    let on = routing_active(relay_alive, f.pac, c.proxies.len());
    State {
        proxies: c.proxies.iter().map(|e| proxy_view(c, e)).collect(),
        active: c.active_proxy().map(|e| e.id.clone()),
        home: c.proxies.iter().map(|e| &e.id).find(|id| **id == c.home_proxy).cloned(),
        failover: c.failover,
        relay_port: c.relay_port,
        relay_error: relay_error(&f.relay, c.system_pac, f.pac),
        apply_errors: vec![],
        on,
        revision: f.revision,
        antigravity: c.antigravity,
        antigravity_installed: f.antigravity_installed,
        env_vars: c.env_vars,
        autostart: f.autostart,
        auto_check_min: c.auto_check_min,
        notify: c.notify,
        theme: theme_view(&c.theme),
        last_update_check: f.last_update_check,
        setup_done: c.setup_done,
        groups: group_views(GROUPS),
        groups_on: c.groups.clone(),
        presets: group_views(PRESETS),
        presets_on: c.presets.clone(),
        extra_domains: c.extra_domains.join("\n"),
        domains: c.domains(),
        apps: app_views(&f.running),
        // переменные стоят и при выключенной Antigravity, но перезапускать её тогда незачем
        stale: f.stale.into_iter().filter(|&id| id != AppId::Antigravity || c.groups.get("antigravity") == Some(&true)).collect(),
        country: f.country,
        ip: f.ip,
        version: env!("CARGO_PKG_VERSION").into(),
        on_since: on_since(on),
        link: f.link,
        guard: GuardView { protect: c.protect, freeze: c.freeze, released: f.released, frozen: f.frozen },
        tools: f.tools,
        servers: c.servers.iter().map(|s| server_view(c, s)).collect(),
    }
}

fn server_view(c: &Config, s: &ServerRecord) -> ServerView {
    ServerView { id: s.id.clone(), host: s.host.clone(), port: s.port, user: s.user.clone(), proxies: c.server_proxies(s) }
}

/// Незнакомое значение в настройках значит то же, что «system»: тема как в Windows.
fn theme_view(saved: &str) -> Theme {
    match saved {
        "light" => Theme::Light,
        "dark" => Theme::Dark,
        _ => Theme::System,
    }
}

/// Наборы адресов для окна: что отклоняется, ему знать незачем.
fn group_views(sets: &[hosts::Group]) -> Vec<Group> {
    let view = |g: &hosts::Group| Group {
        id: g.id.into(),
        name: g.name.into(),
        hint: g.hint.into(),
        domains: g.domains.iter().map(|&d| d.into()).collect(),
    };
    sets.iter().map(view).collect()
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

fn app_views(running: &HashSet<&'static str>) -> Vec<AppView> {
    APPS.iter()
        .map(|a| AppView { id: a.app_id(), name: a.name.into(), running: running.contains(a.id) })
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
pub(crate) fn state_view(app: &AppHandle, c: &Config) -> State {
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
        link: lock(&st.link).clone(),
        frozen: lock(&st.frozen).clone(),
        released: st.released.load(Ordering::SeqCst),
        tools: tools_view(c),
        last_update_check: updater::last_check(),
        stale: airoute_core::tools::stale::stale(),
    };
    let apply_errors = lock(&st.apply_errors).clone();
    State { apply_errors, ..build_state(c, facts, track_on) }
}

/// Отдать свежее состояние окну и трею. Только под apply_guard.
pub(crate) fn publish_state(app: &AppHandle, c: &Config) -> State {
    // всё, что зависит от настроек и не должно ждать своего часа
    pac_guard::settings_changed(c);
    background::settings_changed(c);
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
    use airoute_contract::AppId;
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
            link: LinkView { phase: LinkPhase::Reconnecting, since: 5, reason: "нет ответа".into(), next_try_at: Some(9), on_backup: false },
            frozen: vec![FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 3 }],
            released: false,
            tools: ToolsView { claude_code: ToolView { installed: true, connected: true, running: false }, ..Default::default() },
            last_update_check: Some(4),
            stale: vec![],
        }
    }

    fn state_of(c: &Config, f: StateFacts) -> Value {
        serde_json::to_value(build_state(c, f, |on| if on { 1000 } else { 0 })).unwrap()
    }

    fn sample() -> Config {
        let mut c = Config { relay_port: 18765, system_pac: true, extra_domains: vec!["a.com".into(), "b.org".into()], ..Config::default() };
        c.proxies = vec![proxy("p1", "Мой", "10.0.0.1"), proxy("p2", "", "10.0.0.2")];
        c.active = "p2".into();
        c.presets.insert("cursor".into(), true);
        c.groups.insert("openai".into(), false);
        c
    }

    /// Как выглядят эти ключи и типы в JSON, проверяет договор (airoute-contract); здесь — что в них кладётся.
    #[test]
    fn state_json_is_exactly_what_the_ui_reads() {
        let c = sample();
        let display = |i: usize| c.proxies[i].proxy.display();
        let sets = |list: &[hosts::Group]| list.iter().map(|g| json!({"id": g.id, "name": g.name, "hint": g.hint, "domains": g.domains})).collect::<Vec<_>>();
        let mut expected = json!({
            "proxies": [
                {"id": "p1", "name": "Мой", "scheme": "http", "display": display(0), "active": false, "incomplete": false},
                {"id": "p2", "name": display(1), "scheme": "http", "display": display(1), "active": true, "incomplete": false},
            ],
            "active": "p2",
            "home": null,
            "failover": true,
            "relayPort": 18765,
            "relayError": "",
            "applyErrors": [],
            "on": true,
            "revision": 7,
            "antigravity": false,
            "antigravityInstalled": false,
            "envVars": false,
            "autostart": true,
            "autoCheckMin": 10,
            "notify": true,
            "theme": "system",
            "lastUpdateCheck": 4,
            "stale": [],
            "setupDone": false,
            "groups": sets(GROUPS),
            "groupsOn": {"antigravity": true, "claude": true, "openai": false, "other": true},
            "presets": sets(PRESETS),
            "presetsOn": {"cursor": true},
            "extraDomains": "a.com\nb.org",
            "domains": c.domains(),
            "apps": [
                {"id": "claude", "name": "Claude", "running": true},
                {"id": "chatgpt", "name": "ChatGPT", "running": false},
                {"id": "antigravity", "name": "Antigravity", "running": false},
                {"id": "cursor", "name": "Grok Build", "running": true},
            ],
            "country": "DE",
            "ip": "1.2.3.4",
            "version": env!("CARGO_PKG_VERSION"),
            "onSince": 1000,
        });
        // отдельно: одному json! столько ключей не осилить
        expected["link"] = json!({"phase": "reconnecting", "since": 5, "reason": "нет ответа", "nextTryAt": 9, "onBackup": false});
        expected["guard"] = json!({"protect": true, "freeze": true, "released": false,
                "frozen": [{"id": "claude", "name": "Claude", "processes": 3}]});
        expected["servers"] = json!([]);
        expected["tools"] = json!({"claudeCode": {"installed": true, "connected": true, "running": false},
                "codexCli": {"installed": false, "connected": false, "running": false}});
        assert_eq!(state_of(&c, facts()), expected);
    }

    #[test]
    fn unknown_theme_is_shown_as_system() {
        for (saved, shown) in [("system", "system"), ("light", "light"), ("dark", "dark"), ("sepia", "system")] {
            let c = Config { theme: saved.into(), ..sample() };
            assert_eq!(state_of(&c, facts())["theme"], json!(shown), "{saved}");
        }
    }

    #[test]
    fn a_program_whose_route_is_off_needs_no_restart() {
        let stale = |c: &Config| state_of(c, StateFacts { stale: vec![AppId::ChatGpt, AppId::Antigravity], ..facts() })["stale"].clone();
        let mut c = sample();
        c.groups.insert("antigravity".into(), false);
        assert_eq!(stale(&c), json!(["chatgpt"]));
        c.groups.insert("antigravity".into(), true);
        assert_eq!(stale(&c), json!(["chatgpt", "antigravity"]));
    }

    #[test]
    fn state_without_proxies_is_off_and_has_null_active() {
        let c = Config { relay_port: 18765, ..Config::default() };
        let v = state_of(&c, StateFacts { pac: false, ..facts() });
        assert_eq!(v["active"], Value::Null);
        assert_eq!(v["proxies"], json!([]));
        assert_eq!((&v["on"], &v["onSince"]), (&json!(false), &json!(0)));
    }

    #[test]
    fn home_is_shown_only_while_that_proxy_exists() {
        for (saved, shown) in [("p1", json!("p1")), ("", Value::Null), ("gone", Value::Null)] {
            let c = Config { home_proxy: saved.into(), ..sample() };
            assert_eq!(state_of(&c, facts())["home"], shown, "{saved}");
        }
    }

    #[test]
    fn relay_is_alive_only_on_saved_port_with_live_listener() {
        let c = sample();
        for f in [StateFacts { listener_running: false, ..facts() }, StateFacts { relay: RelayState::Ready(1), ..facts() }, StateFacts { relay: RelayState::Starting, ..facts() }] {
            let v = state_of(&c, f);
            assert_eq!(v["on"], json!(false));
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
