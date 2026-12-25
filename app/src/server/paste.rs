//! Разбор вставленного: `root@203.0.113.5`, `203.0.113.5:2222`, команда ssh или кусок письма хостинга.
//! Берётся только однозначное: два разных пароля в письме — значит, ни один.

use std::net::{Ipv4Addr, Ipv6Addr};

/// Что удалось взять из вставленного.
#[derive(Debug, Default, PartialEq)]
pub struct Taken {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub user: Option<String>,
    pub password: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Host,
    Port,
    User,
    Password,
}

/// Слова названия строки. Панель хостинга, почта и базы — не вход на сервер.
const FOREIGN: [&str; 16] = [
    "панел",
    "panel",
    "vnc",
    "кабинет",
    "billing",
    "биллинг",
    "ftp",
    "mysql",
    "database",
    "mail",
    "почт",
    "dns",
    "шлюз",
    "gateway",
    "маск",
    "netmask",
];

fn kind(label: &str) -> Option<Kind> {
    let label = label.to_lowercase();
    if label.split_whitespace().count() > 5 || FOREIGN.iter().any(|word| label.contains(word)) {
        return None;
    }
    let words: Vec<&str> = label.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let any = |names: &[&str]| words.iter().any(|word| names.contains(word));
    if any(&["пароль", "password", "passwd", "pass", "pwd"]) {
        Some(Kind::Password)
    } else if any(&["порт", "port"]) {
        Some(Kind::Port)
    } else if any(&["логин", "login", "user", "username", "пользователь", "пользователя", "юзер"]) {
        Some(Kind::User)
    } else {
        any(&["ip", "ipv4", "ipv6", "адрес", "address", "host", "hostname", "хост", "сервер", "сервера", "server", "ssh"])
            .then_some(Kind::Host)
    }
}

/// Строка письма «название: значение».
fn labelled(line: &str) -> Option<(Kind, &str)> {
    let at = [":", "\t", "=", " - ", " — ", " – "].iter().filter_map(|sep| Some((line.find(sep)?, sep.len()))).min()?;
    Some((kind(&line[..at.0])?, line[at.0 + at.1..].trim()))
}

fn ip(text: &str) -> bool {
    text.parse::<Ipv4Addr>().is_ok() || text.parse::<Ipv6Addr>().is_ok()
}

fn domain(text: &str) -> bool {
    let mut labels = text.split('.').rev();
    let tld = labels.next().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(char::is_alphabetic));
    let good = |label: &str| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    tld && text.contains('.') && labels.all(good)
}

fn user_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 32 && text.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn password(text: &str) -> bool {
    (4..=128).contains(&text.chars().count())
        && !text.contains(char::is_whitespace)
        && !text.starts_with("http")
        && !text.chars().all(|c| c == '*' || c == '•')
}

/// `[user[:password]@]host[:port]`, IPv6 в скобках или без порта.
fn address(text: &str) -> Option<Taken> {
    let text = text.strip_prefix("ssh://").unwrap_or(text).trim_end_matches('/');
    let (who, rest) = text.rsplit_once('@').map_or(("", text), |(who, rest)| (who, rest));
    let (host, port) = if let Some(inside) = rest.strip_prefix('[') {
        let (host, tail) = inside.split_once(']')?;
        (host, tail.strip_prefix(':'))
    } else if rest.parse::<Ipv6Addr>().is_ok() {
        (rest, None)
    } else {
        rest.split_once(':').map_or((rest, None), |(host, port)| (host, Some(port)))
    };
    if !ip(host) && !domain(host) {
        return None;
    }
    let port = match port {
        Some(port) => Some(port.parse().ok().filter(|&p| p > 0)?),
        None => None,
    };
    let (user, pass) = who.split_once(':').map_or((who, ""), |(user, pass)| (user, pass));
    Some(Taken {
        host: Some(host.into()),
        port,
        user: user_name(user).then(|| user.into()),
        password: (!pass.is_empty()).then(|| pass.into()),
    })
}

/// `ssh [-p 2222] root@203.0.113.5`.
fn command(line: &str) -> Option<Taken> {
    let mut words = line.strip_prefix("ssh ")?.split_whitespace();
    let (mut found, mut port) = (None, None);
    while let Some(word) = words.next() {
        if word == "-p" {
            port = words.next().and_then(|p| p.parse().ok());
        } else if found.is_none() {
            found = address(word);
        }
    }
    found.map(|taken| Taken { port: port.or(taken.port), ..taken })
}

/// Строка письма из одного `root@203.0.113.5`; почтовый адрес сюда не попадает.
fn login_word(line: &str) -> Option<Taken> {
    let found = address(line).filter(|_| line.contains('@') && !line.contains(char::is_whitespace))?;
    (found.user.as_deref() == Some("root") || found.host.as_deref().is_some_and(ip)).then_some(found)
}

/// Значение, только если все найденные совпадают.
fn single<T: PartialEq>(values: Vec<T>) -> Option<T> {
    let mut values = values.into_iter();
    let first = values.next()?;
    values.all(|other| other == first).then_some(first)
}

/// Адрес из нескольких названных: IPv4 важнее IPv6, а тот — имени.
fn best_host(hosts: Vec<String>) -> Option<String> {
    let ranks: [fn(&str) -> bool; 3] = [|h| h.parse::<Ipv4Addr>().is_ok(), |h| h.parse::<Ipv6Addr>().is_ok(), domain];
    let found = ranks.iter().map(|fits| hosts.iter().filter(|h| fits(h)).cloned().collect::<Vec<_>>()).find(|hosts| !hosts.is_empty())?;
    single(found)
}

/// Адрес в тексте без подписи: годится, только если он один.
fn loose_host(text: &str) -> Option<String> {
    let words = text
        .lines()
        .filter(|line| !FOREIGN.iter().any(|word| line.to_lowercase().contains(word)))
        .flat_map(|line| line.split(|c: char| c.is_whitespace() || ",;()<>\"'".contains(c)))
        .map(|word| word.trim_end_matches(['.', ':']));
    let ips: Vec<String> = words.filter(|word| ip(word) && !word.starts_with("255.") && !word.starts_with("0.")).map(Into::into).collect();
    best_host(ips)
}

pub fn take_apart(text: &str) -> Taken {
    let text = text.trim();
    let single_line = !text.contains('\n');
    let alone = || address(text).filter(|_| !text.contains(char::is_whitespace));
    if let Some(taken) = command(text).filter(|_| single_line).or_else(alone) {
        return taken;
    }
    let (mut hosts, mut ports, mut users, mut passwords) = (vec![], vec![], vec![], vec![]);
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty()).peekable();
    while let Some(line) = lines.next() {
        let found = command(line).or_else(|| login_word(line)).or_else(|| {
            let (kind, mut value) = labelled(line)?;
            // значение бывает строкой ниже названия
            if value.is_empty() {
                value = lines.next_if(|next| labelled(next).is_none())?;
            }
            Some(match kind {
                Kind::Host => command(value).or_else(|| address(value))?,
                Kind::Port => Taken { port: value.parse().ok().filter(|&p| p > 0), ..Taken::default() },
                Kind::User => Taken { user: user_name(value).then(|| value.into()), ..Taken::default() },
                Kind::Password => Taken { password: password(value).then(|| value.into()), ..Taken::default() },
            })
        });
        if let Some(found) = found {
            hosts.extend(found.host);
            ports.extend(found.port);
            users.extend(found.user);
            passwords.extend(found.password);
        }
    }
    let host = if hosts.is_empty() { loose_host(text) } else { best_host(hosts) };
    Taken { host, port: single(ports), user: single(users), password: single(passwords) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(host: &str, port: Option<u16>, user: Option<&str>, password: Option<&str>) -> Taken {
        let own = |s: &str| s.to_string();
        Taken { host: Some(own(host)).filter(|h| !h.is_empty()), port, user: user.map(own), password: password.map(own) }
    }

    #[test]
    fn one_line_forms() {
        assert_eq!(take_apart("203.0.113.5"), taken("203.0.113.5", None, None, None));
        assert_eq!(take_apart("root@203.0.113.5"), taken("203.0.113.5", None, Some("root"), None));
        assert_eq!(take_apart(" 203.0.113.5:2222 "), taken("203.0.113.5", Some(2222), None, None));
        assert_eq!(take_apart("ssh root@203.0.113.5 -p 2222"), taken("203.0.113.5", Some(2222), Some("root"), None));
        assert_eq!(take_apart("ssh -p 22 admin@vps.example.net"), taken("vps.example.net", Some(22), Some("admin"), None));
        assert_eq!(take_apart("ssh://root:pa:ss@203.0.113.5:22"), taken("203.0.113.5", Some(22), Some("root"), Some("pa:ss")));
        assert_eq!(take_apart("2001:db8::1"), taken("2001:db8::1", None, None, None));
        assert_eq!(take_apart("root@[2001:db8::1]:2222"), taken("2001:db8::1", Some(2222), Some("root"), None));
    }

    #[test]
    fn a_hoster_letter() {
        let letter = "Ваш сервер готов!\n\nIP-адрес: 203.0.113.5\nЛогин: root\nПароль: Xy7!a:b=c\nПорт SSH: 22\n\nС уважением";
        assert_eq!(take_apart(letter), taken("203.0.113.5", Some(22), Some("root"), Some("Xy7!a:b=c")));
        let english = "Server IP\t203.0.113.7\nUsername\troot\nRoot password\tq1W2e3R4t5\nIPv6: 2001:db8::7\nHostname: vps7.example.com";
        assert_eq!(take_apart(english), taken("203.0.113.7", None, Some("root"), Some("q1W2e3R4t5")));
        let below = "IP адрес сервера:\n203.0.113.9\nПароль root:\nsecret-pass";
        assert_eq!(take_apart(below), taken("203.0.113.9", None, None, Some("secret-pass")));
    }

    #[test]
    fn the_panel_and_the_network_are_not_the_server() {
        let letter = "Панель управления: https://my.example.com\nЛогин от панели: client1\nПароль от панели: aaaaaaaa\n\
                      IP: 203.0.113.5\nМаска: 255.255.255.0\nШлюз: 203.0.113.1\nПароль сервера: bbbbbbbb";
        assert_eq!(take_apart(letter), taken("203.0.113.5", None, None, Some("bbbbbbbb")));
        assert_eq!(take_apart("Сервер 203.0.113.5 активирован, DNS 8.8.8.8"), taken("", None, None, None));
        assert_eq!(take_apart("Ваш сервер 203.0.113.5 активирован."), taken("203.0.113.5", None, None, None));
    }

    #[test]
    fn ambiguity_takes_nothing() {
        let two = "IP: 203.0.113.5\nIP: 203.0.113.6\nPassword: first1234\nPassword: second1234\nLogin: root";
        assert_eq!(take_apart(two), taken("", None, Some("root"), None));
        assert_eq!(take_apart("Пароль: указан в личном кабинете"), taken("", None, None, None));
        assert_eq!(take_apart("Password: ********"), taken("", None, None, None));
        assert_eq!(take_apart("Вопросы пишите на\nsupport@example.com"), taken("", None, None, None));
        assert_eq!(take_apart("E-mail: client@example.com\nIP: 203.0.113.5"), taken("203.0.113.5", None, None, None));
        assert_eq!(take_apart("просто текст"), taken("", None, None, None));
    }
}
