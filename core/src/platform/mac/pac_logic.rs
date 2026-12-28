//! Чистая часть системного PAC: разбор и команды networksetup, учёт по сетевым службам.
//! Без обращений к системе — проверяется `core/tests/mac_pac.rs`.

use crate::owned::{Ledger, Store};
use serde::{Deserialize, Serialize};

/// Настройка автонастройки одной службы. Порядок полей — часть канонической записи учёта.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Proxy {
    pub enabled: bool,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub name: String,
    pub enabled: bool,
}

/// Ответ `-listallnetworkservices`: первая строка — пояснение, выключенные службы помечены `*`.
pub fn parse_services(out: &str) -> Vec<Service> {
    out.lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty() && !l.starts_with("An asterisk"))
        .map(|l| match l.strip_prefix('*') {
            Some(name) => Service { name: name.to_string(), enabled: false },
            None => Service { name: l.to_string(), enabled: true },
        })
        .collect()
}

/// Ответ `-getautoproxyurl`: строки `URL: …` (или `(null)`) и `Enabled: Yes|No`.
pub fn parse_autoproxy(out: &str) -> Result<Proxy, String> {
    let field = |name: &str| out.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
    let (Some(url), Some(enabled)) = (field("URL:"), field("Enabled:")) else {
        return Err("не удалось разобрать ответ networksetup".into());
    };
    let url = if url == "(null)" { "" } else { url };
    Ok(Proxy { enabled: enabled == "Yes", url: url.to_string() })
}

/// Отказ networksetup. Об ошибке он пишет строкой `** Error:` и не всегда ненулевым кодом.
pub fn failure(success: bool, stdout: &str, stderr: &str) -> Option<String> {
    let all = format!("{stdout}\n{stderr}");
    if success && !all.contains("** Error") {
        return None;
    }
    let low = all.to_lowercase();
    if low.contains("admin privileges") || low.contains("authoriz") || low.contains("not permitted") {
        return Some("macOS требует пароль администратора, чтобы изменить настройки прокси".into());
    }
    let text = all.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    Some(format!("networksetup отказал: {}", if text.is_empty() { "без объяснения" } else { &text }))
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

pub fn list_args() -> Vec<String> {
    args(&["-listallnetworkservices"])
}

pub fn get_args(service: &str) -> Vec<String> {
    args(&["-getautoproxyurl", service])
}

/// Команды, приводящие службу к `p`. `-setautoproxyurl` сам включает автонастройку, поэтому состояние — после.
/// Убрать адрес совсем networksetup не умеет: пустой адрес — это только выключение.
pub fn set_args(service: &str, p: &Proxy) -> Vec<Vec<String>> {
    let state = args(&["-setautoproxystate", service, if p.enabled { "on" } else { "off" }]);
    match p.url.is_empty() {
        true => vec![state],
        false => vec![args(&["-setautoproxyurl", service, &p.url]), state],
    }
}

fn pac_url_prefix(port: u16) -> String {
    format!("http://127.0.0.1:{port}/proxy.pac")
}

pub fn versioned_url(port: u16, version: i64) -> String {
    format!("{}?v={version}", pac_url_prefix(port))
}

fn versioned(tail: &str) -> bool {
    tail.strip_prefix("/proxy.pac?v=").is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

pub fn matches_pac(url: &str, port: u16) -> bool {
    url.strip_prefix(&format!("http://127.0.0.1:{port}")).is_some_and(versioned)
}

/// Наш адрес с любым портом.
fn any_pac_url(url: &str) -> bool {
    url.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.find('/').map(|i| rest.split_at(i)))
        .is_some_and(|(port, tail)| port.parse::<u16>().is_ok() && versioned(tail))
}

/// Выключенная служба с нашим адресом — это «пусто»: так выглядит снятая настройка, где раньше адреса не было.
pub fn normal(p: Proxy) -> Proxy {
    match !p.enabled && any_pac_url(&p.url) {
        true => Proxy::default(),
        false => p,
    }
}

fn ours(p: &Proxy, port: u16) -> bool {
    p.enabled && matches_pac(&p.url, port)
}

pub fn json(p: &Proxy) -> Result<String, String> {
    serde_json::to_string(p).map_err(|e| e.to_string())
}

fn parse(text: &str) -> Result<Proxy, String> {
    serde_json::from_str(text).map_err(|e| format!("сохранённые настройки прокси macOS не читаются: {e}"))
}

pub trait Net {
    fn services(&self) -> Result<Vec<Service>, String>;
    fn query(&self, service: &str) -> Result<Proxy, String>;
    fn set(&self, service: &str, p: &Proxy) -> Result<(), String>;
}

pub const NS: &str = "macos";

pub fn key_of(service: &str) -> String {
    format!("pac:{service}")
}

fn service_of(key: &str) -> Option<&str> {
    key.strip_prefix("pac:")
}

/// Наше — если автонастройка включена именно с адресом, который поставил AIRoute.
pub fn owns(cur: Option<&str>, applied: &str) -> bool {
    let (Some(Ok(cur)), Ok(applied)) = (cur.map(parse), parse(applied)) else { return false };
    cur.enabled && cur.url == applied.url
}

pub struct NetStore<'a>(pub &'a dyn Net);

impl Store for NetStore<'_> {
    fn ns(&self) -> String {
        NS.into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let service = service_of(key).ok_or_else(|| format!("неизвестный ключ настроек прокси: {key}"))?;
        json(&normal(self.0.query(service)?)).map(Some)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        let service = service_of(key).ok_or_else(|| format!("неизвестный ключ настроек прокси: {key}"))?;
        let p = v.map(parse).transpose()?.unwrap_or_default();
        self.0.set(service, &p)
    }
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        owns(cur, applied)
    }
}

fn named(service: &str, e: String) -> String {
    format!("служба «{service}»: {e}")
}

/// Состояния всех включённых служб. Нечитаемая в счёт не идёт.
fn states(net: &dyn Net) -> Vec<Proxy> {
    net.services().unwrap_or_default().iter().filter(|s| s.enabled).filter_map(|s| net.query(&s.name).ok()).collect()
}

/// Действующий PAC из ответа `scutil --proxy`: то, чем на деле пользуются программы (у VPN он свой). Только
/// верхний уровень: в `__SCOPED__` лежат настройки отдельных интерфейсов.
pub fn effective_pac(out: &str) -> Proxy {
    let mut depth = 0;
    let mut pac = Proxy::default();
    for line in out.lines().map(str::trim) {
        if line.ends_with('{') {
            depth += 1;
        } else if line == "}" {
            depth -= 1;
        } else if depth == 1 {
            match line.split_once(" : ") {
                Some(("ProxyAutoConfigEnable", v)) => pac.enabled = v == "1",
                Some(("ProxyAutoConfigURLString", v)) => pac.url = v.to_string(),
                _ => {}
            }
        }
    }
    pac
}

/// Службам наш PAC поставлен, а действует не он.
pub fn overridden(announced: bool, effective: &Proxy, port: u16) -> bool {
    announced && !ours(effective, port)
}

/// (наш PAC у всех служб, наш PAC хоть у одной)
pub fn coverage(net: &dyn Net, port: u16) -> (bool, bool) {
    let states = states(net);
    (!states.is_empty() && states.iter().all(|p| ours(p, port)), states.iter().any(|p| ours(p, port)))
}

/// Сняли или заменили ли наш адрес там, куда AIRoute его ставил. Выключенные и исчезнувшие службы не в счёт.
pub fn displaced(net: &dyn Net, l: &Ledger) -> bool {
    let store = NetStore(net);
    let services = net.services().unwrap_or_default();
    l.keys(&store).unwrap_or_default().iter().any(|key| {
        let Some(name) = service_of(key) else { return false };
        if !services.iter().any(|s| s.enabled && s.name == name) {
            return false;
        }
        let (Ok(Some(applied)), Ok(cur)) = (l.applied(&store, key), net.query(name)) else { return false };
        parse(&applied).is_ok_and(|a| cur.url != a.url || !cur.enabled)
    })
}

/// Учёта нет, а служба указывает на наш PAC: он потерян, исходным считаем «без автонастройки».
fn adopt_leftover(net: &dyn Net, l: &Ledger, service: &str, port: u16) -> Result<(), String> {
    let (store, key) = (NetStore(net), key_of(service));
    if l.has(&store, &key)? {
        return Ok(());
    }
    let cur = normal(net.query(service)?);
    if !matches_pac(&cur.url, port) {
        return Ok(());
    }
    l.adopt(&store, &key, Some(&json(&Proxy::default())?), &json(&cur)?)
}

fn announce(net: &dyn Net, l: &Ledger, service: &str, url: &str) -> Result<(), String> {
    l.apply(&NetStore(net), &key_of(service), &json(&Proxy { enabled: true, url: url.to_string() })?)
}

/// Какой файл автонастройки и под какой версией адреса объявлен в этом запуске.
pub struct Announced {
    pub body: String,
    pub version: i64,
}

/// Прежняя версия, пока не менялись файл и порт и адрес где-то стоит; новая всегда больше прежней.
pub fn next_version(last: Option<&Announced>, current: &[Proxy], port: u16, body: &str, now_ms: i64) -> i64 {
    match last {
        Some(a) if a.body == body && current.iter().any(|p| p.url == versioned_url(port, a.version)) => a.version,
        Some(a) => now_ms.max(a.version + 1),
        None => now_ms,
    }
}

/// Ставит или возвращает автонастройку у всех служб. Неудача с одной не мешает остальным.
#[allow(clippy::too_many_arguments)]
pub fn set_pac(net: &dyn Net, l: &Ledger, on: bool, port: u16, body: &str, announced: &mut Option<Announced>, now_ms: i64) -> Result<(), String> {
    let store = NetStore(net);
    let recorded: Vec<String> = l.keys(&store)?.iter().filter_map(|k| service_of(k).map(String::from)).collect();
    let mut errors = Vec::new();
    // пустой список — сбой, а не «служб не стало»: по нему ничего не забываем
    let listed = net.services().and_then(|s| match s.is_empty() {
        true => Err("macOS не отдала список сетевых служб".to_string()),
        false => Ok(s),
    });
    let services = match listed {
        Ok(services) => {
            for gone in recorded.iter().filter(|r| !services.iter().any(|s| s.name == **r)) {
                l.forget(&store, &key_of(gone))?;
            }
            services
        }
        Err(e) => {
            errors.push(e);
            recorded.iter().map(|n| Service { name: n.clone(), enabled: true }).collect()
        }
    };
    // выключенную службу не настраиваем, но своё у неё возвращаем
    let targets: Vec<&str> = services.iter().filter(|s| s.enabled || !on && recorded.contains(&s.name)).map(|s| s.name.as_str()).collect();
    if on && targets.is_empty() && errors.is_empty() {
        errors.push("в macOS нет включённых сетевых служб".into());
    }
    let version = on.then(|| next_version(announced.as_ref(), &states(net), port, body, now_ms));
    for service in targets {
        let result = adopt_leftover(net, l, service, port).and_then(|()| match version {
            Some(version) => announce(net, l, service, &versioned_url(port, version)),
            None => l.release(&store, &key_of(service)).map(|_| ()),
        });
        match result {
            Err(e) => errors.push(named(service, e)),
            Ok(()) => {
                if let Some(version) = version {
                    *announced = Some(Announced { body: body.to_string(), version });
                }
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

/// Службы, появившиеся после включения: им тот же адрес, остальные не трогаются. Ok(true) — нашлись новые.
pub fn pick_up(net: &dyn Net, l: &Ledger, port: u16, version: i64) -> Result<bool, String> {
    let store = NetStore(net);
    let (mut found, mut errors) = (false, Vec::new());
    for s in net.services()?.into_iter().filter(|s| s.enabled) {
        if l.has(&store, &key_of(&s.name))? {
            continue;
        }
        found = true;
        let result = adopt_leftover(net, l, &s.name, port).and_then(|()| announce(net, l, &s.name, &versioned_url(port, version)));
        errors.extend(result.err().map(|e| named(&s.name, e)));
    }
    if errors.is_empty() { Ok(found) } else { Err(errors.join("; ")) }
}
