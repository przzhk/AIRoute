//! Правила адресов: что идёт через прокси, что отклоняется, что напрямую.
//! Одни правила для PAC и для релея, поэтому разойтись они не могут.

use crate::config::{normalize_domain, Config};
use crate::hosts::{Group, GROUPS, PRESETS};
use crate::proxy::looks_like_host;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Proxy,
    /// Телеметрия и реклама: не открывается ни через прокси, ни напрямую.
    Block,
    /// Отклоняет только релей: PAC отвечает так, будто такой записи нет.
    BlockInRelay,
}

/// Запись покрывает адрес и его поддомены; решает самая точная из подходящих.
#[derive(Debug, Default)]
pub struct Rules {
    /// Что знают и PAC, и релей: только Proxy и Block.
    shared: BTreeMap<String, Route>,
    /// Запреты релея лежат отдельно, чтобы не менять ответ PAC.
    relay_only: BTreeSet<String>,
}

impl Rules {
    pub fn new(c: &Config) -> Rules {
        Rules::build(&enabled(c), &c.extra_domains)
    }

    /// `groups` — только включённые, `own` — свои адреса как их ввели.
    fn build(groups: &[&Group], own: &[String]) -> Rules {
        let mut r = Rules::default();
        r.shared.extend(groups.iter().flat_map(|g| g.domains).map(|d| (d.to_string(), Route::Proxy)));
        // после адресов: при равенстве запрет одного набора главнее прокси другого
        r.shared.extend(groups.iter().flat_map(|g| g.blocked).map(|d| (d.to_string(), Route::Block)));
        r.relay_only.extend(groups.iter().flat_map(|g| g.blocked_in_relay).map(|d| d.to_string()));
        // свой адрес главнее всего: идёт через прокси и снимает встроенные запреты на себе и ниже
        for own in own.iter().filter_map(|d| normalize_domain(d)) {
            r.shared.retain(|host, route| *route == Route::Proxy || !within(host, &own));
            r.relay_only.retain(|host| !within(host, &own));
            r.shared.insert(own, Route::Proxy);
        }
        r
    }

    /// Что делать с адресом без порта и скобок (см. `host_of`). None — записи нет.
    pub fn of(&self, host: &str) -> Option<Route> {
        self.entry(host).map(|(_, route)| route)
    }

    /// Решающая запись: сам адрес или ближайший из родительских, и что с ним делать.
    fn entry(&self, host: &str) -> Option<(String, Route)> {
        let host = host.strip_suffix('.').unwrap_or(host).to_lowercase();
        let mut name = host.as_str();
        loop {
            let shared = self.shared.get(name).copied();
            if shared != Some(Route::Block) && self.relay_only.contains(name) {
                return Some((name.into(), Route::BlockInRelay));
            }
            if let Some(route) = shared {
                return Some((name.into(), route));
            }
            name = name.split_once('.')?.1;
        }
    }

    /// Адреса, которые идут через прокси: по алфавиту и без повторов.
    pub fn proxied(&self) -> Vec<String> {
        self.shared.iter().filter(|(_, route)| **route == Route::Proxy).map(|(host, _)| host.clone()).collect()
    }
}

/// Включённые наборы адресов: сначала основные группы, потом готовые наборы.
fn enabled(c: &Config) -> Vec<&'static Group> {
    let on = |flags: &BTreeMap<String, bool>, g: &Group| flags.get(g.id) == Some(&true);
    let groups = GROUPS.iter().filter(|g| on(&c.groups, g));
    groups.chain(PRESETS.iter().filter(|g| on(&c.presets, g))).collect()
}

/// Ответ окну на «куда пойдёт этот адрес».
#[derive(Debug, PartialEq, Serialize)]
pub struct RouteOf {
    pub host: String,
    /// "proxy", "blocked" или "direct".
    pub route: &'static str,
    /// Набор, чья запись решила. None — свой адрес или адреса нет ни в одном включённом наборе.
    pub group: Option<&'static str>,
}

/// Куда пойдёт адрес, когда AIRoute включён: по тем же правилам, что у PAC и релея. Адрес — как его вводят
/// или копируют из строки браузера.
pub fn route_of(c: &Config, address: &str) -> Result<RouteOf, String> {
    let host = typed_host(address).ok_or("Это не похоже на адрес. Введите, например, claude.ai.")?;
    let own: Vec<String> = c.extra_domains.iter().filter_map(|d| normalize_domain(d)).collect();
    let decided = Rules::new(c).entry(&host);
    let group = decided.as_ref().filter(|(name, _)| !own.contains(name)).and_then(|(name, route)| {
        let holds = |g: &&&Group| {
            let list = match route {
                Route::Proxy => g.domains,
                Route::Block => g.blocked,
                Route::BlockInRelay => g.blocked_in_relay,
            };
            list.contains(&name.as_str())
        };
        enabled(c).iter().find(holds).map(|g| g.id)
    });
    let route = match decided {
        Some((_, Route::Proxy)) => "proxy",
        Some((_, Route::Block | Route::BlockInRelay)) => "blocked",
        None => "direct",
    };
    Ok(RouteOf { host, route, group })
}

/// Имя сайта так, как его увидит PAC: без протокола, порта и пути, строчными буквами, национальные домены — в punycode.
fn typed_host(address: &str) -> Option<String> {
    let text = address.trim();
    if let Ok(ip) = text.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        return Some(ip.to_string());
    }
    let text = text.strip_prefix("*.").unwrap_or(text);
    let url = if text.contains("://") { text.to_string() } else { format!("http://{text}") };
    let url = url::Url::parse(&url).ok()?;
    let host = url.host_str()?.trim_matches(|c| c == '[' || c == ']').trim_matches('.');
    looks_like_host(host).then(|| host.to_string())
}

/// Адрес равен `parent` или лежит под ним.
fn within(host: &str, parent: &str) -> bool {
    host.strip_suffix(parent).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// «сайт:порт» или «[IPv6]:порт» → сайт.
pub fn host_of(target: &str) -> &str {
    target.rsplit_once(':').map(|x| x.0).unwrap_or(target).trim_matches(|c| c == '[' || c == ']')
}

/// Файл автонастройки: адреса из правил идут только в релей (запрещённые он отклонит), остальное напрямую.
/// Запасного DIRECT нет нарочно: не достучавшись до релея, браузер молча открыл бы сайт с настоящего IP,
/// а Chromium ещё и минуты обходил бы релей для всех адресов из списка.
/// Его читают и старые движки JScript (WinHTTP, WinINet), поэтому только ES3. Одинаковые настройки дают
/// одинаковый текст: по нему решается, заставлять ли Windows перечитывать файл.
pub fn build_pac(rules: &Rules, port: u16) -> String {
    // объект здесь — множество адресов: в ES3 другого нет
    let table = rules.shared.keys().map(|host| format!("{}:1", js_string(host)));
    let table = table.collect::<Vec<_>>().join(", ");
    format!(
        r#"// AIRoute: адреса из списка идут только в релей (телеметрию и рекламу он отклоняет), остальное напрямую.
// Если релей не отвечает, адреса из списка не открываются: напрямую сервис увидел бы настоящий IP.
var R = {{{table}}};
function FindProxyForURL(url, host) {{
  var h = host.toLowerCase();
  if (h.charAt(h.length - 1) === ".") h = h.substring(0, h.length - 1);
  for (;;) {{
    if (R.hasOwnProperty(h)) return "PROXY 127.0.0.1:{port}";
    var i = h.indexOf(".");
    if (i < 0) return "DIRECT";
    h = h.substring(i + 1);
  }}
}}
"#
    )
}

/// Строка для ES3. Кавычек и обратной черты в адресе не бывает (их отсекает normalize_domain),
/// а всё не из ASCII пишется кодами: кодировку файла движок угадывает по-своему.
fn js_string(s: &str) -> String {
    let body: String = s.encode_utf16().map(|u| match u8::try_from(u) {
        Ok(b) if b.is_ascii_graphic() => char::from(b).to_string(),
        _ => format!("\\u{u:04x}"),
    }).collect();
    format!("\"{body}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    // в настоящих списках один адрес не бывает сразу и разрешён, и запрещён, поэтому наборы здесь свои
    const ONE: Group = Group {
        id: "one",
        name: "",
        hint: "",
        domains: &["a.example", "same.example", "quiet.example"],
        blocked: &["bad.a.example"],
        blocked_in_relay: &["logs.example"],
    };
    const TWO: Group = Group {
        id: "two",
        name: "",
        hint: "",
        domains: &["bad.a.example"],
        blocked: &["same.example"],
        blocked_in_relay: &["quiet.example"],
    };

    #[test]
    fn a_block_beats_a_proxy_entry_of_another_group_and_the_own_address_beats_both() {
        for groups in [[&ONE, &TWO], [&TWO, &ONE]] {
            let r = Rules::build(&groups, &[]);
            assert_eq!(r.of("same.example"), Some(Route::Block));
            assert_eq!(r.of("bad.a.example"), Some(Route::Block));
            assert_eq!(r.of("x.quiet.example"), Some(Route::BlockInRelay));
            // для PAC запрета релея нет: адрес идёт так же, как без него
            assert_eq!(r.proxied(), ["a.example", "quiet.example"]);
            assert!(build_pac(&r, 1).contains(r#""quiet.example":1"#));
            let own = Rules::build(&groups, &["same.example".into(), "quiet.example".into()]);
            assert_eq!((own.of("same.example"), own.of("quiet.example")), (Some(Route::Proxy), Some(Route::Proxy)));
        }
    }

    fn settings() -> Config {
        let mut c = Config { extra_domains: vec!["Example.com".into(), "api.claude.ai".into(), "пример.рф".into()], ..Config::default() };
        c.groups.insert("openai".into(), false);
        c.presets.insert("perplexity".into(), true);
        c
    }

    #[test]
    fn route_of_an_address_as_typed() {
        let c = settings();
        for (typed, host, route, group) in [
            ("claude.ai", "claude.ai", "proxy", Some("claude")),
            ("  HTTPS://Claude.AI:443/chat?x=1 ", "claude.ai", "proxy", Some("claude")),
            ("user:pass@docs.claude.ai.", "docs.claude.ai", "proxy", Some("claude")),
            ("*.perplexity.ai", "perplexity.ai", "proxy", Some("perplexity")),
            ("api.claude.ai", "api.claude.ai", "proxy", None),
            ("a.example.com/path", "a.example.com", "proxy", None),
            ("a.claude.ai", "a.claude.ai", "blocked", Some("claude")),
            ("http-intake.logs.us5.datadoghq.com", "http-intake.logs.us5.datadoghq.com", "blocked", Some("claude")),
            ("chatgpt.com", "chatgpt.com", "direct", None),
            ("ya.ru", "ya.ru", "direct", None),
            ("localhost:8080", "localhost", "direct", None),
            ("127.0.0.1", "127.0.0.1", "direct", None),
            ("[::1]:80", "::1", "direct", None),
            ("::1", "::1", "direct", None),
        ] {
            assert_eq!(route_of(&c, typed), Ok(RouteOf { host: host.into(), route, group }), "{typed}");
        }
        for typed in ["", "  ", "claude", "два слова", "https://", "a b.com", "http://[zz]/"] {
            assert!(route_of(&c, typed).is_err(), "{typed}");
        }
        assert_eq!(route_of(&c, "пример.рф").unwrap().host, "xn--e1afmkfd.xn--p1ai");
    }

    /// Ответ совпадает с тем, что делают PAC (есть ли адрес в таблице) и релей (отклоняет ли он его).
    #[test]
    fn route_of_agrees_with_pac_and_relay_for_every_listed_address() {
        let mut c = Config::default();
        c.presets.insert("cursor".into(), true);
        let rules = Rules::new(&c);
        let pac = build_pac(&rules, 1);
        for g in enabled(&c) {
            for &name in g.domains.iter().chain(g.blocked).chain(g.blocked_in_relay) {
                for host in [name.to_string(), format!("zz.{name}")] {
                    let answer = route_of(&c, &host).unwrap();
                    let blocked = matches!(rules.of(&host), Some(Route::Block | Route::BlockInRelay));
                    assert_eq!(answer.route == "blocked", blocked, "{host}");
                    assert_eq!(answer.route == "proxy", !blocked && rules.of(&host) == Some(Route::Proxy), "{host}");
                    if answer.route == "proxy" {
                        assert!(answer.group.is_some(), "{host}");
                        let listed = host.split('.').enumerate().any(|(i, _)| {
                            pac.contains(&format!("\"{}\":1", host.split('.').skip(i).collect::<Vec<_>>().join(".")))
                        });
                        assert!(listed, "{host}");
                    }
                }
            }
        }
    }

    #[test]
    fn pac_output_is_byte_exact() {
        let r = Rules::build(&[&ONE], &["b.example".into(), "пример.рф".into()]);
        let want = r#"// AIRoute: адреса из списка идут только в релей (телеметрию и рекламу он отклоняет), остальное напрямую.
// Если релей не отвечает, адреса из списка не открываются: напрямую сервис увидел бы настоящий IP.
var R = {"a.example":1, "b.example":1, "bad.a.example":1, "quiet.example":1, "same.example":1, "\u043f\u0440\u0438\u043c\u0435\u0440.\u0440\u0444":1};
function FindProxyForURL(url, host) {
  var h = host.toLowerCase();
  if (h.charAt(h.length - 1) === ".") h = h.substring(0, h.length - 1);
  for (;;) {
    if (R.hasOwnProperty(h)) return "PROXY 127.0.0.1:18800";
    var i = h.indexOf(".");
    if (i < 0) return "DIRECT";
    h = h.substring(i + 1);
  }
}
"#;
        assert_eq!(build_pac(&r, 18800), want);
        assert!(build_pac(&Rules::default(), 18800).contains("\nvar R = {};\n"));
    }
}
