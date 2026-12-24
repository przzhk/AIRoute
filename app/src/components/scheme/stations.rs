//! Какие станции стоят на схеме и что под каждой написано. Без DOM.

use crate::kit::routing::{app_key, is_installed, is_routed};
use airoute_contract::{AppId, Group, LinkPhase, OptionName, State};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StationId {
    App(AppId),
    /// Всё остальное, что идёт через прокси.
    Rest,
}

impl StationId {
    pub fn key(self) -> &'static str {
        match self {
            StationId::App(id) => app_key(id),
            StationId::Rest => "rest",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub id: StationId,
    pub name: String,
    /// Идёт через прокси по выбору человека. Выключенная станция висит отдельно от линии.
    pub on: bool,
    pub frozen: bool,
    pub status: &'static str,
    /// Адреса, по трафику которых на ветке бегут капсулы.
    pub domains: Vec<String>,
    /// Значок последней станции, когда за ней один сервис.
    pub logo: Option<String>,
}

fn domains_of<'a>(groups: &'a [Group], id: &str) -> &'a [String] {
    groups.iter().find(|g| g.id == id).map_or(&[], |g| &g.domains)
}

fn waits(phase: LinkPhase) -> bool {
    matches!(phase, LinkPhase::Starting | LinkPhase::Checking)
}

fn status(phase: LinkPhase, on: bool, frozen: bool, running: bool, installed: bool) -> &'static str {
    match () {
        () if frozen => "Заморожен",
        () if phase == LinkPhase::Off || !on => "Напрямую",
        () if !installed => "Сайт в браузере",
        () if !running => "Не запущен",
        () if phase == LinkPhase::Online => "Работает",
        () if waits(phase) => "Ждёт проверки",
        () => "Нет связи",
    }
}

/// Всё, что идёт через прокси помимо программ: наборы, «другие» и свои адреса.
fn rest(state: &State) -> Option<Station> {
    let presets: Vec<&Group> = state.presets.iter().filter(|p| p.id != "cursor" && state.presets_on.get(&p.id) == Some(&true)).collect();
    let other = state.groups_on.get("other") == Some(&true);
    let extra: Vec<&str> = state.extra_domains.split('\n').map(str::trim).filter(|d| !d.is_empty()).collect();
    let count = presets.len() + usize::from(other) + extra.len();
    if count == 0 {
        return None;
    }
    // один сервис называется по имени и со своим значком, несколько — общей станцией
    let single = presets.first().filter(|_| count == 1);
    let phase = state.link.phase;
    let mut domains: Vec<String> = presets.iter().flat_map(|p| p.domains.iter().cloned()).collect();
    if other {
        domains.extend_from_slice(domains_of(&state.groups, "other"));
    }
    domains.extend(extra.into_iter().map(String::from));
    Some(Station {
        id: StationId::Rest,
        name: single.map_or_else(|| "Другие адреса".into(), |p| p.name.clone()),
        logo: single.map(|p| p.id.clone()),
        on: true,
        frozen: false,
        status: match phase {
            LinkPhase::Off => "Напрямую",
            LinkPhase::Online => "Через прокси",
            _ if waits(phase) => "Ждёт проверки",
            _ if count == 1 => "Закрыт",
            _ => "Закрыты",
        },
        domains,
    })
}

pub fn stations(state: &State, installed: &HashMap<AppId, bool>) -> Vec<Station> {
    let apps = state.apps.iter().filter_map(|a| {
        let route = a.id.route();
        let on = is_routed(state, &route);
        let here = is_installed(a, installed);
        if !on && !here {
            return None;
        }
        let frozen = state.guard.frozen.iter().any(|f| f.id == a.id);
        let domains = match &route {
            OptionName::Preset(id) => domains_of(&state.presets, id),
            OptionName::Group(id) => domains_of(&state.groups, id),
            _ => &[],
        };
        Some(Station {
            id: StationId::App(a.id),
            name: a.name.clone(),
            on,
            frozen,
            status: status(state.link.phase, on, frozen, a.running, here),
            domains: domains.to_vec(),
            logo: None,
        })
    });
    apps.chain(rest(state)).collect()
}

/// Открытые программы, идущие через прокси: после выключения они выйдут в сеть обычным адресом.
pub fn exposed(state: &State) -> impl Iterator<Item = (AppId, &str)> {
    let open = state.apps.iter().filter(|a| state.on && a.running && is_routed(state, &a.id.route()));
    open.map(|a| (a.id, a.name.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_contract::{AppView, FrozenView, GuardView, LinkView, Theme, ToolsView};

    fn group(id: &str, domain: &str) -> Group {
        Group { id: id.into(), name: id.into(), hint: String::new(), domains: vec![domain.into()] }
    }

    fn app(id: AppId, name: &str, running: bool) -> AppView {
        AppView { id, name: name.into(), running }
    }

    fn switches(on: &[&str], off: &[&str]) -> std::collections::BTreeMap<String, bool> {
        on.iter().map(|id| (id.to_string(), true)).chain(off.iter().map(|id| (id.to_string(), false))).collect()
    }

    fn state() -> State {
        State {
            revision: 1,
            proxies: vec![],
            active: None,
            failover: true,
            relay_port: 17890,
            relay_error: String::new(),
            on: true,
            on_since: 0,
            antigravity: false,
            antigravity_installed: false,
            env_vars: false,
            autostart: true,
            auto_check_min: 10,
            notify: true,
            theme: Theme::System,
            setup_done: true,
            groups: vec![group("claude", "claude.ai"), group("openai", "chatgpt.com"), group("antigravity", "antigravity.google"), group("other", "perplexity.ai")],
            groups_on: switches(&["claude", "openai"], &["antigravity"]),
            presets: vec![group("cursor", "cursor.sh"), group("github", "github.com")],
            presets_on: switches(&[], &[]),
            extra_domains: String::new(),
            domains: vec![],
            apps: vec![
                app(AppId::Claude, "Claude", true),
                app(AppId::ChatGpt, "ChatGPT", false),
                app(AppId::Antigravity, "Antigravity", false),
                app(AppId::Cursor, "Grok Build", false),
            ],
            country: "NL".into(),
            ip: String::new(),
            version: "2.5.0".into(),
            link: LinkView { phase: LinkPhase::Online, ..LinkView::default() },
            guard: GuardView { protect: true, freeze: true, released: false, frozen: vec![] },
            tools: ToolsView::default(),
            last_update_check: None,
        }
    }

    fn last(state: &State) -> Station {
        stations(state, &HashMap::new()).pop().expect("станции есть")
    }

    #[test]
    fn only_installed_or_routed_apps_stand_and_other_addresses_share_a_station() {
        let missing = HashMap::from([(AppId::Antigravity, false), (AppId::Cursor, false)]);
        let list: Vec<_> = stations(&state(), &missing).iter().map(|s| (s.id.key(), s.status)).collect();
        assert_eq!(list, [("claude", "Работает"), ("chatgpt", "Не запущен")]);

        let installed: Vec<_> = stations(&state(), &HashMap::new()).iter().skip(2).map(|s| (s.id.key(), s.on, s.status)).collect();
        assert_eq!(installed, [("antigravity", false, "Напрямую"), ("cursor", false, "Напрямую")]);

        let web = State { groups_on: switches(&["claude", "openai", "other"], &[]), presets_on: switches(&["github"], &[]), ..state() };
        let rest = stations(&web, &missing).pop().expect("станция остальных адресов");
        assert_eq!(rest.name, "Другие адреса");
        assert_eq!(rest.domains, ["github.com", "perplexity.ai"]);
        let one = State { presets_on: switches(&["github"], &[]), ..state() };
        let single = last(&one);
        assert_eq!((single.name.as_str(), single.logo.as_deref(), single.status), ("github", Some("github"), "Через прокси"));
        let link = LinkView { phase: LinkPhase::Blocked, ..LinkView::default() };
        let broken = State { link, ..one.clone() };
        assert_eq!(last(&broken).status, "Закрыт");
        let two = State { extra_domains: "a.example".into(), ..broken };
        assert_eq!((rest.logo, last(&two).status), (None, "Закрыты"));
        let own = State { extra_domains: "a.example\n\n b.example ".into(), ..state() };
        assert_eq!(last(&own).domains, ["a.example", "b.example"]);
    }

    #[test]
    fn a_frozen_app_and_the_warning_before_turning_off() {
        let frozen = vec![FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 3 }];
        let st = State { guard: GuardView { protect: true, freeze: true, released: false, frozen }, ..state() };
        let first = stations(&st, &HashMap::new()).remove(0);
        assert_eq!((first.frozen, first.status), (true, "Заморожен"));
        let names = |st: &State| exposed(st).map(|(_, name)| name.to_string()).collect::<Vec<_>>();
        assert_eq!(names(&st), ["Claude"]);
        assert!(names(&State { on: false, ..state() }).is_empty());
    }
}
