//! Состояние программы, собранное из адреса страницы. Без времени и без DOM: часы передаются снаружи.

use super::data;
use airoute_contract::{AppId, AppView, FrozenView, GuardView, LinkPhase, LinkView, ServerView, State, Theme, Tool, ToolView, ToolsView};
use std::collections::BTreeMap;

/// Программы: имя в адресе страницы, обычное и длинное название.
pub const APPS: [(AppId, &str, &str, &str); 4] = [
    (AppId::Claude, "claude", "Claude", "Claude для Windows и Claude Code"),
    (AppId::ChatGpt, "chatgpt", "ChatGPT", "ChatGPT вместе с Codex CLI"),
    (AppId::Antigravity, "antigravity", "Antigravity", "Antigravity IDE Preview"),
    (AppId::Cursor, "cursor", "Grok Build", "Grok Build, бывший Cursor"),
];

const TOOLS: [(Tool, &str); 2] = [(Tool::ClaudeCode, "claudeCode"), (Tool::CodexCli, "codexCli")];

const PHASES: [(LinkPhase, &str); 7] = [
    (LinkPhase::Off, "off"),
    (LinkPhase::Starting, "starting"),
    (LinkPhase::Online, "online"),
    (LinkPhase::Checking, "checking"),
    (LinkPhase::Reconnecting, "reconnecting"),
    (LinkPhase::Offline, "offline"),
    (LinkPhase::Blocked, "blocked"),
];

pub struct Scenario {
    pub state: State,
    /// Что установлено на «этом компьютере».
    pub installed: Vec<AppId>,
    pub running: Vec<AppId>,
}

/// Те из `all`, что названы в `value` через запятую; без параметра — `otherwise`.
fn chosen<T: Copy>(value: Option<String>, all: impl Iterator<Item = (T, &'static str)>, otherwise: &[T]) -> Vec<T> {
    match value {
        None => otherwise.to_vec(),
        Some(value) => all.filter(|(_, key)| value.split(',').any(|v| v == *key)).map(|(x, _)| x).collect(),
    }
}

/// Что меняется вместе с фазой связи: страна, причина, заморозка.
pub fn with_phase(s: &State, phase: LinkPhase, now: i64) -> State {
    use LinkPhase::{Blocked, Checking, Off, Offline, Online, Reconnecting, Starting};
    let on = phase != Off;
    let bad = matches!(phase, Reconnecting | Offline | Blocked);
    let country = match phase {
        Blocked => "RU",
        Starting => "",
        _ if s.home.is_some() => "FI",
        _ => "NL",
    };
    let frozen = if bad && s.guard.freeze && !s.guard.released {
        let routed = |id: AppId| {
            APPS.iter().any(|&(app, key, ..)| {
                let group = if app == AppId::ChatGpt { "openai" } else { key };
                app == id && (s.groups_on.get(group) == Some(&true) || s.presets_on.get(key) == Some(&true))
            })
        };
        let held = s.apps.iter().filter(|a| a.running && routed(a.id));
        held.enumerate().map(|(i, a)| FrozenView { id: a.id, name: a.name.clone(), processes: 6 - i }).collect()
    } else {
        Vec::new()
    };
    let reason = match phase {
        Reconnecting => "Прокси не отвечает.",
        Offline => "Нет подключения к сети.",
        Blocked => "Прокси вышел в России.",
        Off | Starting | Online | Checking => "",
    };
    let ip = match phase {
        Online | Checking => "203.0.113.24",
        Blocked => "198.51.100.7",
        _ => "",
    };
    let age = match phase {
        Online => 3_725_000,
        Off => 180_000,
        _ => 90_000,
    };
    State {
        on,
        on_since: if on { now - 3_725_000 } else { 0 },
        country: country.into(),
        ip: ip.into(),
        link: LinkView {
            phase,
            since: now - age,
            reason: reason.into(),
            next_try_at: (phase == Reconnecting).then_some(now + 8000),
            on_backup: s.link.on_backup,
        },
        guard: GuardView { frozen, ..s.guard.clone() },
        ..s.clone()
    }
}

/// `param` — значение параметра адреса по имени.
pub fn scenario(param: impl Fn(&str) -> Option<String>, now: i64) -> Scenario {
    let has = |name: &str| param(name).is_some();
    let asked = param("demo");
    let phase = PHASES.iter().find(|(_, key)| asked.as_deref() == Some(*key)).map_or(LinkPhase::Online, |p| p.0);
    let long = has("long");
    let ids = APPS.map(|a| a.0);
    let keys = || APPS.iter().map(|&(id, key, ..)| (id, key));
    let installed = chosen(param("apps"), keys(), &ids);
    let mut running = chosen(param("running"), keys(), &[AppId::Claude, AppId::ChatGpt]);
    running.retain(|id| installed.contains(id));
    let routed = chosen(param("routed"), keys(), &ids);
    let tools = chosen(param("tools"), TOOLS.into_iter(), &[Tool::ClaudeCode]);
    let empty = has("noproxy");
    let theme = match param("theme").as_deref() {
        Some("dark") => Theme::Dark,
        Some("light") => Theme::Light,
        _ => Theme::System,
    };
    let apps = APPS.map(|(id, _, name, long_name)| AppView {
        id,
        name: if long { long_name } else { name }.into(),
        running: running.contains(&id),
    });
    let count: f64 = param("proxies").and_then(|v| v.trim().parse().ok()).unwrap_or(0.0);
    let mut proxies = if empty {
        Vec::new()
    } else if count > 0.0 {
        data::many_proxies(count as usize)
    } else if long {
        data::long_proxies()
    } else {
        data::proxies()
    };
    if has("backup") {
        proxies.iter_mut().enumerate().for_each(|(i, p)| p.active = i == 1);
    }
    let tool = |id| {
        let installed = tools.contains(&id);
        ToolView { installed, connected: installed && phase != LinkPhase::Off, running: false }
    };
    let on = |list: &[(&str, bool)]| list.iter().map(|&(id, on)| (id.to_string(), on)).collect::<BTreeMap<_, _>>();

    let base = State {
        revision: 1,
        proxies,
        active: (!empty).then(|| if has("backup") { "p2" } else { "p1" }.into()),
        home: (!empty && has("backup")).then(|| "p1".into()),
        failover: true,
        relay_port: 17890,
        relay_error: if has("relay") { "Порт 17890 занят другой программой." } else { "" }.into(),
        apply_errors: vec![],
        on: false,
        on_since: 0,
        antigravity: false,
        antigravity_installed: installed.contains(&AppId::Antigravity),
        env_vars: false,
        autostart: true,
        auto_check_min: 10,
        notify: true,
        theme,
        setup_done: !has("setup"),
        groups: if has("many") { data::many_domains(data::groups()) } else { data::groups() },
        groups_on: on(&[
            ("claude", routed.contains(&AppId::Claude)),
            ("openai", routed.contains(&AppId::ChatGpt)),
            ("antigravity", routed.contains(&AppId::Antigravity)),
            ("other", false),
        ]),
        presets: data::presets(),
        presets_on: on(&[("cursor", routed.contains(&AppId::Cursor)), ("perplexity", true)]),
        extra_domains: String::new(),
        domains: ["claude.ai", "anthropic.com", "chatgpt.com", "openai.com", "antigravity.google"].map(String::from).into(),
        apps: apps.into(),
        country: String::new(),
        ip: String::new(),
        version: "2.7.0".into(),
        link: LinkView { since: now, on_backup: has("backup"), ..LinkView::default() },
        guard: GuardView {
            protect: param("protect").as_deref() != Some("0"),
            freeze: param("freeze").as_deref() != Some("0"),
            released: has("released"),
            frozen: Vec::new(),
        },
        tools: ToolsView { claude_code: tool(Tool::ClaudeCode), codex_cli: tool(Tool::CodexCli) },
        // own=1: запасной p2 стоит на своём сервере
        servers: has("own")
            .then(|| ServerView { id: "s1".into(), host: "203.0.113.10".into(), port: 22, user: "root".into(), proxies: vec!["p2".into()] })
            .into_iter()
            .collect(),
        last_update_check: Some(now - 42 * 60_000),
        stale: if has("restart") { vec![AppId::ChatGpt, AppId::Antigravity] } else { vec![] },
    };
    Scenario { state: with_phase(&base, if empty { LinkPhase::Off } else { phase }, now), installed, running }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_768_467_600_000;

    fn build(query: &[(&str, &str)]) -> Scenario {
        scenario(|name| query.iter().find(|p| p.0 == name).map(|p| p.1.to_string()), NOW)
    }

    fn frozen(s: &State) -> Vec<(AppId, usize)> {
        s.guard.frozen.iter().map(|f| (f.id, f.processes)).collect()
    }

    #[test]
    fn online_by_default() {
        let s = build(&[("demo", "нет такой")]).state;
        assert_eq!((s.link.phase, s.on, s.country.as_str(), s.ip.as_str()), (LinkPhase::Online, true, "NL", "203.0.113.24"));
        assert_eq!((s.link.since, s.on_since, s.link.next_try_at), (NOW - 3_725_000, NOW - 3_725_000, None));
        assert_eq!(s.active.as_deref(), Some("p1"));
        assert!(frozen(&s).is_empty());
    }

    #[test]
    fn phases_change_country_reason_and_times() {
        let start = build(&[]).state;
        let cases = [
            (LinkPhase::Off, "NL", "", "", 180_000),
            (LinkPhase::Starting, "", "", "", 90_000),
            (LinkPhase::Checking, "NL", "203.0.113.24", "", 90_000),
            (LinkPhase::Reconnecting, "NL", "", "Прокси не отвечает.", 90_000),
            (LinkPhase::Offline, "NL", "", "Нет подключения к сети.", 90_000),
            (LinkPhase::Blocked, "RU", "198.51.100.7", "Прокси вышел в России.", 90_000),
        ];
        for (phase, country, ip, reason, age) in cases {
            let s = with_phase(&start, phase, NOW);
            assert_eq!((s.country.as_str(), s.ip.as_str(), s.link.reason.as_str(), s.link.since), (country, ip, reason, NOW - age), "{phase:?}");
            assert_eq!(s.link.next_try_at, (phase == LinkPhase::Reconnecting).then_some(NOW + 8000));
            assert_eq!(s.on, phase != LinkPhase::Off);
        }
    }

    #[test]
    fn broken_link_freezes_running_routed_apps() {
        let s = build(&[("demo", "reconnecting")]).state;
        assert_eq!(frozen(&s), [(AppId::Claude, 6), (AppId::ChatGpt, 5)]);
        // счёт процессов идёт по замороженным, а не по всем программам
        let s = build(&[("demo", "offline"), ("running", "chatgpt,cursor")]).state;
        assert_eq!(frozen(&s), [(AppId::ChatGpt, 6), (AppId::Cursor, 5)]);
        assert!(frozen(&build(&[("demo", "blocked"), ("routed", "")]).state).is_empty());
        assert!(frozen(&build(&[("demo", "blocked"), ("freeze", "0")]).state).is_empty());
        assert!(frozen(&build(&[("demo", "blocked"), ("released", "1")]).state).is_empty());
    }

    #[test]
    fn long_many_and_proxies() {
        let s = build(&[("long", "1")]).state;
        assert_eq!(s.proxies[0].display, "very-long-subdomain.amsterdam-home.example.net:443");
        assert_eq!(s.apps[3].name, "Grok Build, бывший Cursor");

        let s = build(&[("many", "1"), ("long", "1"), ("proxies", "12")]).state;
        assert_eq!((s.groups[0].domains.len(), s.groups[1].domains.len(), s.groups[3].domains.len()), (60, 2, 59));
        assert_eq!(s.groups[0].domains[59], "claude-long-subdomain-number-58.example-content-delivery.com");
        assert_eq!((s.proxies.len(), s.proxies[11].name.as_str()), (12, "Сервер 12"));
        assert!(s.proxies[3].name.starts_with("Очень длинное"));
    }

    #[test]
    fn without_proxy_everything_is_off() {
        let s = build(&[("noproxy", "1"), ("demo", "online"), ("proxies", "3")]).state;
        assert!(s.proxies.is_empty() && s.active.is_none() && !s.on);
    }

    #[test]
    fn apps_limit_what_is_running() {
        let s = build(&[("apps", "claude,cursor"), ("running", "chatgpt,cursor"), ("tools", "codexCli")]);
        assert_eq!(s.installed, [AppId::Claude, AppId::Cursor]);
        assert_eq!(s.running, [AppId::Cursor]);
        assert!(!s.state.antigravity_installed && s.state.tools.codex_cli.connected && !s.state.tools.claude_code.installed);
    }
}
