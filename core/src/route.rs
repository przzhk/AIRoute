//! Правила адресов: что идёт через прокси, что отклоняется, что напрямую.
//! Одни правила для PAC и для релея, поэтому разойтись они не могут.

use crate::config::{normalize_domain, Config};
use crate::hosts::{Group, GROUPS, PRESETS};
use std::collections::{BTreeMap, BTreeSet};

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
        let on = |flags: &BTreeMap<String, bool>, g: &Group| flags.get(g.id) == Some(&true);
        let groups = GROUPS.iter().filter(|g| on(&c.groups, g));
        let presets = PRESETS.iter().filter(|g| on(&c.presets, g));
        Rules::build(&groups.chain(presets).collect::<Vec<_>>(), &c.extra_domains)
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
        let host = host.strip_suffix('.').unwrap_or(host).to_lowercase();
        let mut name = host.as_str();
        loop {
            let shared = self.shared.get(name).copied();
            if shared != Some(Route::Block) && self.relay_only.contains(name) {
                return Some(Route::BlockInRelay);
            }
            if shared.is_some() {
                return shared;
            }
            name = name.split_once('.')?.1;
        }
    }

    /// Адреса, которые идут через прокси: по алфавиту и без повторов.
    pub fn proxied(&self) -> Vec<String> {
        self.shared.iter().filter(|(_, route)| **route == Route::Proxy).map(|(host, _)| host.clone()).collect()
    }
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
