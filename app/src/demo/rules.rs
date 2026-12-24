//! Как «программа» понимает то, что набрал человек, и меняет список прокси. Без DOM и без времени.

use super::data;
use airoute_contract::{Decision, State};

/// Узел и порт из строки прокси, без схемы и пароля.
pub fn proxy_display(raw: &str) -> Option<&str> {
    let raw = raw.trim();
    let is_scheme = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let after_scheme = raw.split_once("://").filter(|(scheme, _)| is_scheme(scheme)).map(|(_, rest)| rest);
    // схема и пароль необязательны: если без них остаётся пусто, они читаются как сам адрес
    let display = [after_scheme, Some(raw)].into_iter().flatten().find_map(|rest| {
        let after_at = rest.split_once('@').map(|(_, host)| host);
        [after_at, Some(rest)].into_iter().flatten().find_map(|s| s.split(['/', '?', '#']).next().filter(|host| !host.is_empty()))
    })?;
    display.contains(':').then_some(display)
}

/// То же со схемой, логином и точками вместо пароля, как отвечает программа.
pub fn proxy_parsed(raw: &str) -> Option<String> {
    let (scheme, rest) = raw.trim().split_once("://").unwrap_or(("http", raw.trim()));
    // «адрес:порт:логин:пароль»
    if let [host, port, user, _] = rest.split(':').collect::<Vec<_>>()[..] {
        if !rest.contains('@') {
            return Some(format!("{scheme}://{user}:•••@{host}:{port}"));
        }
    }
    let user = rest.split_once('@').and_then(|(auth, _)| auth.split_once(':')).map(|(user, _)| format!("{user}:•••@"));
    proxy_display(rest).map(|address| format!("{scheme}://{}{address}", user.unwrap_or_default()))
}

/// Имя сайта из адреса; None — на адрес не похоже.
fn host_of(address: &str) -> Option<String> {
    let text = address.trim().to_lowercase();
    let is_scheme = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase());
    let rest = text.split_once("://").filter(|(scheme, _)| is_scheme(scheme)).map_or(text.as_str(), |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next()?;
    let allowed = |c: char| matches!(c, 'a'..='z' | 'а'..='я' | '0'..='9' | '-');
    let labels: Vec<&str> = host.split('.').collect();
    (labels.len() > 1 && labels.iter().all(|l| !l.is_empty() && l.chars().all(allowed))).then(|| host.to_string())
}

/// Куда пойдёт адрес: узел, id списка, из-за которого так решено, и решение.
pub fn route_of<'a>(s: &'a State, address: &str) -> Option<(String, Option<&'a str>, Decision)> {
    let host = host_of(address)?;
    // как в программе: ответ по спискам, без учёта главного выключателя и связи
    let groups = s.groups.iter().filter(|g| s.groups_on.get(&g.id) == Some(&true));
    let presets = s.presets.iter().filter(|p| s.presets_on.get(&p.id) == Some(&true));
    let covers = |domain: &String| host.strip_suffix(domain.as_str()).is_some_and(|head| head.is_empty() || head.ends_with('.'));
    let list = groups.chain(presets).find(|g| g.domains.iter().any(covers)).map(|g| g.id.as_str());
    let own = s.extra_domains.split('\n').any(|domain| domain == host);
    let route = if host.starts_with("a.") && list.is_some() {
        Decision::Blocked
    } else if list.is_some() || own {
        Decision::Proxy
    } else {
        Decision::Direct
    };
    Some((host, list, route))
}

/// Свои адреса из поля: похожие на адрес и пропущенные.
pub fn split_domains(text: &str) -> (Vec<&str>, Vec<&str>) {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|x| !x.is_empty()).partition(|x| x.contains('.'))
}

pub fn add_proxy(s: &mut State, raw: &str, name: &str) {
    let id = format!("p{}", s.proxies.len() + 1);
    let name = if name.is_empty() { "Новый прокси" } else { name };
    let parsed = proxy_parsed(raw).unwrap_or_else(|| raw.into());
    let (scheme, rest) = parsed.split_once("://").unwrap_or(("http", &parsed));
    let display = rest.rsplit('@').next().unwrap_or(rest);
    let first = s.active.as_deref().is_none_or(str::is_empty);
    s.proxies.push(data::proxy(id.clone(), name.into(), scheme, display.into(), first));
    s.active.get_or_insert(id);
}

pub fn update_proxy(s: &mut State, id: &str, name: &str) {
    if !name.is_empty() {
        s.proxies.iter_mut().filter(|p| p.id == id).for_each(|p| p.name = name.into());
    }
}

pub fn remove_proxy(s: &mut State, id: &str) {
    s.proxies.retain(|p| p.id != id);
    if s.active.as_deref() == Some(id) {
        s.active = s.proxies.first().map(|p| p.id.clone());
    }
    mark_active(s);
}

pub fn set_active(s: &mut State, id: &str) {
    s.active = Some(id.into());
    s.home = None;
    s.link.on_backup = false;
    mark_active(s);
}

fn mark_active(s: &mut State) {
    let active = s.active.as_deref();
    s.proxies.iter_mut().for_each(|p| p.active = active == Some(&p.id));
}

pub fn move_proxy(s: &mut State, id: &str, up: bool) {
    let Some(i) = s.proxies.iter().position(|p| p.id == id) else { return };
    let j = if up { i.checked_sub(1) } else { Some(i + 1) };
    if let Some(j) = j.filter(|&j| j < s.proxies.len()) {
        s.proxies.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::scenario::scenario;

    fn state() -> State {
        scenario(|_| None, 0).state
    }

    fn ids(s: &State) -> Vec<&str> {
        s.proxies.iter().map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn proxy_line() {
        assert_eq!(proxy_display(" socks5://user:pa/ss@example.net:1080/path "), Some("example.net:1080"));
        assert_eq!(proxy_display("example.net:1080?x#y"), Some("example.net:1080"));
        assert_eq!(proxy_display("user:pass@"), Some("user:pass@"));
        assert_eq!(proxy_display("example.net"), None);
        assert_eq!(proxy_display(""), None);
        assert_eq!(proxy_parsed("203.0.113.10:8080:login:secret").as_deref(), Some("http://login:•••@203.0.113.10:8080"));
        assert_eq!(proxy_parsed("socks5://me:secret@fi.example.net:1080").as_deref(), Some("socks5://me:•••@fi.example.net:1080"));
        assert_eq!(proxy_parsed("example.net"), None);
    }

    #[test]
    fn route_by_lists() {
        let s = state();
        let route = |address| route_of(&s, address).map(|(_, list, decision)| (list, decision));
        assert_eq!(route("HTTPS://api.Claude.ai/chat"), Some((Some("claude"), Decision::Proxy)));
        assert_eq!(route("a.openai.com"), Some((Some("openai"), Decision::Blocked)));
        assert_eq!(route("notclaude.ai"), Some((None, Decision::Direct)));
        assert_eq!(route("poe.com"), Some((None, Decision::Direct)));
        assert_eq!(route("просто слова"), None);
        assert_eq!(route("localhost"), None);
    }

    #[test]
    fn own_domains() {
        assert_eq!(split_domains(" a.com,, bad ;b.org\nx "), (vec!["a.com", "b.org"], vec!["bad", "x"]));
    }

    #[test]
    fn proxy_list() {
        let mut s = state();
        move_proxy(&mut s, "p1", true);
        move_proxy(&mut s, "p3", false);
        assert_eq!(ids(&s), ["p1", "p2", "p3"]);
        move_proxy(&mut s, "p3", true);
        assert_eq!(ids(&s), ["p1", "p3", "p2"]);
        remove_proxy(&mut s, "p1");
        assert_eq!((s.active.as_deref(), s.proxies[0].active), (Some("p3"), true));
        update_proxy(&mut s, "p3", "");
        assert_eq!(s.proxies[0].name, "Запасной");
        add_proxy(&mut s, "u:p@h:1", "");
        let added = &s.proxies[2];
        assert_eq!((added.id.as_str(), added.name.as_str(), added.display.as_str(), added.active), ("p3", "Новый прокси", "h:1", false));
    }
}
