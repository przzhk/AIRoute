//! Системный прокси Windows: автонастройка (PAC) через WinINet — у подключения по умолчанию (локальная сеть) и у
//! каждой записи телефонной книги RAS (VPN, PPPoE, модем). Пока такая запись подключена, программы берут настройки
//! из неё, а не из подключения по умолчанию:
//! https://learn.microsoft.com/en-us/windows/win32/api/winhttp/nf-winhttp-winhttpgetieproxyconfigforcurrentuser

use super::util::{from_wide, wide};
use crate::owned::{Ledger, Store};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{Owned, PCWSTR, PWSTR};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::NetworkManagement::Rras::{RasEnumEntriesW, RASENTRYNAMEW};
use windows::Win32::Networking::WinInet::{
    InternetQueryOptionW, InternetSetOptionW, INTERNET_OPTION_PER_CONNECTION_OPTION, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    INTERNET_PER_CONN, INTERNET_PER_CONN_AUTOCONFIG_URL, INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_FLAGS_UI, INTERNET_PER_CONN_OPTIONW,
    INTERNET_PER_CONN_OPTIONW_0,
    INTERNET_PER_CONN_OPTION_LISTW, INTERNET_PER_CONN_PROXY_BYPASS, INTERNET_PER_CONN_PROXY_SERVER, PROXY_TYPE_AUTO_PROXY_URL, PROXY_TYPE_DIRECT,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct PerConn {
    flags: u32,
    server: String,
    bypass: String,
    url: String,
}

fn backup_path() -> PathBuf {
    crate::config::app_dir().join("network-before.json")
}

fn option(dw_option: INTERNET_PER_CONN, value: INTERNET_PER_CONN_OPTIONW_0) -> INTERNET_PER_CONN_OPTIONW {
    INTERNET_PER_CONN_OPTIONW { dwOption: dw_option, Value: value }
}

/// `name` — имя записи RAS с нулём в конце; пустое — подключение по умолчанию.
fn option_list(name: &mut [u16], options: &mut [INTERNET_PER_CONN_OPTIONW]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: std::mem::size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: PWSTR(if name.is_empty() { std::ptr::null_mut() } else { name.as_mut_ptr() }),
        dwOptionCount: options.len() as u32,
        dwOptionError: 0,
        pOptions: options.as_mut_ptr(),
    }
}

/// Забирает строку, выделенную WinINet, и освобождает её.
///
/// # Safety
/// `p` — пустой указатель или строка из ответа InternetQueryOptionW.
unsafe fn take_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let _memory = Owned::new(HGLOBAL(p.0.cast()));
    String::from_utf16_lossy(p.as_wide())
}

fn query_per_conn(entry: Option<&str>) -> Option<PerConn> {
    // FLAGS отдаёт флаги с поправками самой Windows (без неудавшегося автоопределения), FLAGS_UI — как их выставил
    // человек; записываются они всегда через FLAGS:
    // https://learn.microsoft.com/en-us/windows/win32/api/wininet/ns-wininet-internet_per_conn_optiona
    query_as(INTERNET_PER_CONN(INTERNET_PER_CONN_FLAGS_UI), entry).or_else(|| query_as(INTERNET_PER_CONN_FLAGS, entry))
}

fn query_as(flags: INTERNET_PER_CONN, entry: Option<&str>) -> Option<PerConn> {
    let mut name = entry.map(wide).unwrap_or_default();
    let mut options = [flags, INTERNET_PER_CONN_PROXY_SERVER, INTERNET_PER_CONN_PROXY_BYPASS, INTERNET_PER_CONN_AUTOCONFIG_URL]
        .map(|o| option(o, Default::default()));
    let mut list = option_list(&mut name, &mut options);
    let mut size = list.dwSize;
    // SAFETY: список указывает на name и options, строки из ответа освобождает take_string
    unsafe {
        InternetQueryOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some((&raw mut list).cast::<c_void>()), &mut size).ok()?;
        let [flags, server, bypass, url] = options.map(|o| o.Value);
        Some(PerConn { flags: flags.dwValue, server: take_string(server.pszValue), bypass: take_string(bypass.pszValue), url: take_string(url.pszValue) })
    }
}

fn set_per_conn(entry: Option<&str>, p: &PerConn) -> Result<(), String> {
    let mut name = entry.map(wide).unwrap_or_default();
    let (mut server, mut bypass, mut url) = (wide(&p.server), wide(&p.bypass), wide(&p.url));
    // пустое значение передаётся пустым указателем: так Windows его убирает
    let text = |w: &mut Vec<u16>| INTERNET_PER_CONN_OPTIONW_0 { pszValue: PWSTR(if w.len() > 1 { w.as_mut_ptr() } else { std::ptr::null_mut() }) };
    let mut options = [
        option(INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_OPTIONW_0 { dwValue: p.flags }),
        option(INTERNET_PER_CONN_PROXY_SERVER, text(&mut server)),
        option(INTERNET_PER_CONN_PROXY_BYPASS, text(&mut bypass)),
        option(INTERNET_PER_CONN_AUTOCONFIG_URL, text(&mut url)),
    ];
    let list = option_list(&mut name, &mut options);
    // SAFETY: список и строки живут до конца вызовов
    unsafe {
        InternetSetOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some((&raw const list).cast::<c_void>()), list.dwSize)
            .map_err(|_| "Windows не приняла настройки прокси")?;
        InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0)
            .and_then(|()| InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0))
            .map_err(|_| "Windows приняла настройки прокси, но не обновила их у программ")?;
    }
    // проверяем, что Windows действительно применила то, что просили
    let now = query_per_conn(entry).ok_or("не удалось прочитать настройки прокси Windows после изменения")?;
    if &now != p {
        return Err("Windows не применила настройки прокси".into());
    }
    Ok(())
}

fn parse(text: &str) -> Result<PerConn, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn json(p: &PerConn) -> Result<String, String> {
    serde_json::to_string(p).map_err(|e| e.to_string())
}

/// Имена всех записей RAS: и общих, и личных.
fn ras_entries() -> Result<Vec<String>, String> {
    const BUFFER_TOO_SMALL: u32 = 603;
    let each = std::mem::size_of::<RASENTRYNAMEW>();
    let blank = RASENTRYNAMEW { dwSize: each as u32, ..Default::default() };
    let mut found = vec![blank];
    loop {
        let (mut size, mut count) = ((found.len() * each) as u32, 0);
        // SAFETY: size — настоящий размер буфера, у первой записи стоит dwSize
        let code = unsafe { RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(found.as_mut_ptr()), &mut size, &mut count) };
        match code {
            0 => return Ok(found.iter().take(count as usize).map(|e| from_wide(&e.szEntryName)).collect()),
            BUFFER_TOO_SMALL => found = vec![blank; size as usize / each + 1],
            e => return Err(format!("Windows не отдала список VPN-подключений (ошибка {e})")),
        }
    }
}

/// Настройки прокси по подключениям: None — по умолчанию, Some — имя записи RAS. Тесты подставляют своё.
trait Net {
    fn entries(&self) -> Result<Vec<String>, String>;
    fn query(&self, entry: Option<&str>) -> Result<PerConn, String>;
    fn set(&self, entry: Option<&str>, p: &PerConn) -> Result<(), String>;
}

struct WinInet;

impl Net for WinInet {
    fn entries(&self) -> Result<Vec<String>, String> {
        ras_entries()
    }
    fn query(&self, entry: Option<&str>) -> Result<PerConn, String> {
        query_per_conn(entry).ok_or_else(|| "не удалось прочитать настройки прокси Windows".into())
    }
    fn set(&self, entry: Option<&str>, p: &PerConn) -> Result<(), String> {
        set_per_conn(entry, p)
    }
}

/// Ключ учёта: «pac» — подключение по умолчанию (так он назывался всегда), «pac:имя» — запись RAS.
fn key_of(entry: Option<&str>) -> String {
    entry.map_or_else(|| "pac".into(), |name| format!("pac:{name}"))
}

fn entry_of(key: &str) -> Option<&str> {
    key.strip_prefix("pac:")
}

struct NetStore<'a>(&'a dyn Net);

impl Store for NetStore<'_> {
    fn ns(&self) -> String {
        PacStore.ns()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        json(&self.0.query(entry_of(key))?).map(Some)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        let p = match v {
            Some(t) => parse(t).map_err(|e| format!("сохранённые настройки прокси Windows не читаются: {e}"))?,
            None => PerConn { flags: PROXY_TYPE_DIRECT, ..Default::default() },
        };
        self.0.set(entry_of(key), &p)
    }
    fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
        PacStore.restore_value(original, cur, applied)
    }
    fn owns(&self, key: &str, cur: Option<&str>, applied: &str) -> bool {
        PacStore.owns(key, cur, applied)
    }
}

/// Системный прокси Windows (настройки WinINet) как хранилище для учёта.
/// Значение — JSON всех четырёх параметров: флаги, сервер, исключения и адрес автонастройки.
pub struct PacStore;

impl Store for PacStore {
    fn ns(&self) -> String {
        "windows".into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        NetStore(&WinInet).get(key)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        NetStore(&WinInet).set(key, v)
    }
    fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
        let mut prior = parse(original.as_deref().ok_or("Нет резервной копии PAC")?)?;
        let now = parse(cur.ok_or("Нет текущих настроек PAC")?)?;
        let ours = parse(applied)?;
        // Адрес и флаги меняет AIRoute, остальные поля принадлежат пользователю.
        prior.server = now.server;
        prior.bypass = now.bypass;
        let changed = now.flags ^ ours.flags;
        prior.flags = (prior.flags & !changed) | (now.flags & changed);
        json(&prior).map(Some)
    }
    /// Наше — если включена автонастройка именно с адресом, который поставил AIRoute.
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        let (Some(Ok(cur)), Ok(applied)) = (cur.map(parse), parse(applied)) else { return false };
        cur.url == applied.url
    }
}

fn pac_url_prefix(port: u16) -> String {
    format!("http://127.0.0.1:{port}/proxy.pac")
}

fn versioned_url(port: u16, version: i64) -> String {
    format!("{}?v={version}", pac_url_prefix(port))
}

fn matches_pac(url: &str, port: u16) -> bool {
    url.strip_prefix(&pac_url_prefix(port)).and_then(|tail| tail.strip_prefix("?v="))
        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

fn ours(p: &PerConn, port: u16) -> bool {
    p.flags & PROXY_TYPE_AUTO_PROXY_URL != 0 && matches_pac(&p.url, port)
}

/// Наш PAC у всех подключений. Запись RAS, которую Windows не читает, в счёт не идёт.
fn all_ours(net: &dyn Net, port: u16) -> bool {
    let entries = net.entries().unwrap_or_default();
    net.query(None).is_ok_and(|p| ours(&p, port)) && entries.iter().all(|n| net.query(Some(n)).map_or(true, |p| ours(&p, port)))
}

/// Наш PAC хотя бы у одного подключения: тогда его кто-то должен отдавать.
fn any_ours(net: &dyn Net, port: u16) -> bool {
    let entries = net.entries().unwrap_or_default();
    std::iter::once(None).chain(entries.iter().map(|n| Some(n.as_str()))).any(|e| net.query(e).is_ok_and(|p| ours(&p, port)))
}

/// Действует ли прокси: программы смотрят на наш PAC, каким бы подключением ни пользовались.
pub fn pac_active(port: u16) -> bool {
    all_ours(&WinInet, port)
}

/// Указывает ли Windows на PAC этого порта хоть где-то.
pub fn pac_announced(port: u16) -> bool {
    any_ours(&WinInet, port)
}

/// Windows указывает на наш PAC, а в учёте о системном прокси нет ничего: учёт потерян.
pub fn pac_leftover(port: u16) -> bool {
    Ledger::standard().keys(&PacStore).is_ok_and(|keys| keys.is_empty()) && pac_announced(port)
}

/// Сняли или заменили ли наш адрес там, куда AIRoute его ставил.
fn displaced(net: &dyn Net, l: &Ledger) -> bool {
    let store = NetStore(net);
    let entries = net.entries().unwrap_or_default();
    l.keys(&store).unwrap_or_default().iter().any(|key| {
        // записи, которой больше нет в телефонной книге, снимать было некому
        if entry_of(key).is_some_and(|name| !entries.iter().any(|e| e == name)) {
            return false;
        }
        let (Ok(Some(applied)), Ok(cur)) = (l.applied(&store, key), net.query(entry_of(key))) else { return false };
        parse(&applied).is_ok_and(|a| cur.url != a.url || cur.flags & PROXY_TYPE_AUTO_PROXY_URL == 0)
    })
}

pub fn pac_displaced() -> bool {
    displaced(&WinInet, &Ledger::standard())
}

/// Что переносить из network-before.json: None — переносить нечего.
fn legacy_decision(cur: &PerConn, port: u16, backup: impl FnOnce() -> std::io::Result<Vec<u8>>) -> Result<Option<PerConn>, String> {
    if cur.flags & PROXY_TYPE_AUTO_PROXY_URL == 0 || !matches_pac(&cur.url, port) {
        return Ok(None);
    }
    match backup() {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| format!("network-before.json повреждён: {e}. Настройки прокси Windows не трогаю.")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("не удалось прочитать network-before.json: {e}")),
    }
}

/// Учёта нет, а подключение указывает на наш PAC — значит, он потерян (owned.json удалили): исходным считаем
/// «без сценария», иначе свой же адрес мы возвращали бы вечно. У подключения по умолчанию от версий до 2.1.2 мог
/// остаться network-before.json — тогда исходное берётся из него.
fn adopt_leftover(net: &dyn Net, l: &Ledger, entry: Option<&str>, port: u16, legacy: &Path) -> Result<(), String> {
    let (store, key) = (NetStore(net), key_of(entry));
    if l.has(&store, &key)? {
        return Ok(());
    }
    let cur = net.query(entry)?;
    if !matches_pac(&cur.url, port) {
        return Ok(());
    }
    let backup = match entry {
        None => legacy_decision(&cur, port, || std::fs::read(legacy))?,
        Some(_) => None,
    };
    let from_file = backup.is_some();
    let original = backup.unwrap_or_else(|| PerConn { flags: cur.flags & !PROXY_TYPE_AUTO_PROXY_URL | PROXY_TYPE_DIRECT, url: String::new(), ..cur.clone() });
    l.adopt(&store, &key, Some(&json(&original)?), &json(&cur)?)?;
    if from_file {
        let _ = std::fs::remove_file(legacy);
    }
    Ok(())
}

/// Ставит подключению наш адрес; ручной прокси и исключения остаются как были.
fn announce(net: &dyn Net, l: &Ledger, entry: Option<&str>, url: &str) -> Result<(), String> {
    let cur = net.query(entry)?;
    let want = PerConn { flags: PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_PROXY_URL, server: cur.server, bypass: cur.bypass, url: url.to_string() };
    l.apply(&NetStore(net), &key_of(entry), &json(&want)?)
}

fn named(entry: Option<&str>, e: String) -> String {
    entry.map_or_else(|| e.clone(), |name| format!("подключение «{name}»: {e}"))
}

/// Какой файл автонастройки и под какой версией адреса объявлен в этом запуске.
struct Announced {
    body: String,
    version: i64,
}

static ANNOUNCED: Mutex<Option<Announced>> = Mutex::new(None);

/// Версия для адреса. Прежняя, пока не менялись файл и порт (порт записан и в нём): иначе Windows заставляет все
/// программы перечитывать настройки прокси. Новая — в миллисекундах и всегда больше: два изменения подряд не получат один адрес.
fn next_version(last: Option<&Announced>, current_url: &str, port: u16, body: &str, now_ms: i64) -> i64 {
    match last {
        Some(a) if a.body == body && current_url == versioned_url(port, a.version) => a.version,
        Some(a) => now_ms.max(a.version + 1),
        None => now_ms,
    }
}

/// Ставит или возвращает автонастройку у всех подключений. Неудача с одним не мешает остальным.
fn set_pac(net: &dyn Net, l: &Ledger, on: bool, port: u16, body: &str, legacy: &Path, announced: &mut Option<Announced>) -> Result<(), String> {
    let store = NetStore(net);
    let recorded = l.keys(&store)?;
    let mut errors = Vec::new();
    let entries = match net.entries() {
        Ok(names) => {
            // запись удалили из телефонной книги вместе с её настройками: возвращать некуда
            for key in recorded.iter().filter(|k| entry_of(k).is_some_and(|n| !names.iter().any(|x| x == n))) {
                l.forget(&store, key)?;
            }
            names
        }
        Err(e) => {
            errors.push(e);
            recorded.iter().filter_map(|k| entry_of(k).map(String::from)).collect()
        }
    };
    let version = match on {
        true => Some(next_version(announced.as_ref(), &net.query(None)?.url, port, body, chrono::Utc::now().timestamp_millis())),
        false => None,
    };
    for entry in std::iter::once(None).chain(entries.iter().map(|n| Some(n.as_str()))) {
        let result = adopt_leftover(net, l, entry, port, legacy).and_then(|()| match version {
            Some(version) => announce(net, l, entry, &versioned_url(port, version)),
            None => l.release(&store, &key_of(entry)).map(|_| ()),
        });
        match result {
            Err(e) => errors.push(named(entry, e)),
            Ok(()) if entry.is_none() => {
                if let Some(version) = version {
                    *announced = Some(Announced { body: body.to_string(), version });
                }
            }
            Ok(()) => {}
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

/// Подключения, появившиеся после включения (новый VPN): им тот же адрес, остальные не трогаются — снятый кем-то
/// адрес здесь не возвращается. Ok(true) — нашлись новые.
fn pick_up(net: &dyn Net, l: &Ledger, port: u16, version: i64, legacy: &Path) -> Result<bool, String> {
    let store = NetStore(net);
    let (mut found, mut errors) = (false, Vec::new());
    for name in net.entries()? {
        let entry = Some(name.as_str());
        if l.has(&store, &key_of(entry))? {
            continue;
        }
        found = true;
        let result = adopt_leftover(net, l, entry, port, legacy).and_then(|()| announce(net, l, entry, &versioned_url(port, version)));
        errors.extend(result.err().map(|e| named(entry, e)));
    }
    if errors.is_empty() { Ok(found) } else { Err(errors.join("; ")) }
}

/// `body` — файл автонастройки, который сейчас отдаёт релей.
pub fn set_system_pac(on: bool, port: u16, body: &str) -> Result<(), String> {
    set_pac(&WinInet, &Ledger::standard(), on, port, body, &backup_path(), &mut crate::lock(&ANNOUNCED))
}

/// Только при включённом прокси. До первого включения в этом запуске адреса ещё нет — и делать нечего.
pub fn pac_pick_up(port: u16) -> Result<bool, String> {
    let Some(version) = crate::lock(&ANNOUNCED).as_ref().map(|a| a.version) else { return Ok(false) };
    pick_up(&WinInet, &Ledger::standard(), port, version, &backup_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[test]
    fn merge_independent_windows_changes() {
        let original = r#"{"flags":8,"server":"old","bypass":"old","url":"prior"}"#;
        let current = r#"{"flags":7,"server":"new","bypass":"new","url":"our"}"#;
        let applied = r#"{"flags":5,"server":"old","bypass":"old","url":"our"}"#;
        let value = PacStore.restore_value(Some(original.to_owned()), Some(current), applied).unwrap().unwrap();
        let result: PerConn = serde_json::from_str(&value).unwrap();
        assert_eq!(result, PerConn {flags: 10, server: "new".into(), bypass: "new".into(), url: "prior".into()});
    }

    #[test]
    fn reapply_failure_then_restart_restores_only_owned_pac_fields() {
        use crate::owned::Released;
        struct MockPac(RefCell<String>);
        impl Store for MockPac {
            fn ns(&self) -> String { PacStore.ns() }
            fn get(&self, _: &str) -> Result<Option<String>, String> { Ok(Some(self.0.borrow().clone())) }
            fn set(&self, _: &str, v: Option<&str>) -> Result<(), String> {
                let text = v.unwrap();
                if text.contains("failed") { return Err("WinINet отказал".into()); }
                self.0.replace(text.to_string());
                Ok(())
            }
            fn owns(&self, key: &str, cur: Option<&str>, applied: &str) -> bool {
                PacStore.owns(key, cur, applied)
            }
            fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
                PacStore.restore_value(original, cur, applied)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::at(dir.path().join("owned.json"));
        let state = MockPac(RefCell::new(r#"{"flags":8,"server":"old","bypass":"old","url":"prior"}"#.into()));
        ledger.apply(&state, "pac", r#"{"flags":5,"server":"old","bypass":"old","url":"ours"}"#).unwrap();
        state.0.replace(r#"{"flags":7,"server":"edited","bypass":"edited","url":"ours"}"#.into());
        assert!(ledger.apply(&state, "pac", r#"{"flags":5,"server":"edited","bypass":"edited","url":"failed"}"#).is_err());
        let reopened = Ledger::at(ledger.path());
        assert_eq!(reopened.release(&state, "pac").unwrap(), Released::Restored);
        let result: PerConn = serde_json::from_str(&state.0.borrow()).unwrap();
        assert_eq!(result, PerConn { flags: 10, server: "edited".into(), bypass: "edited".into(), url: "prior".into() });
    }

    #[test]
    fn match_only_exact_versioned_pac() {
        assert!(matches_pac("http://127.0.0.1:123/proxy.pac?v=42", 123));
        assert!(!matches_pac("http://127.0.0.1:123/proxy.pac", 123));
        assert!(!matches_pac("http://127.0.0.1:123/proxy.pac.other", 123));
    }

    #[test]
    fn pac_version_is_digits_only_and_port_exact() {
        assert!(matches_pac("http://127.0.0.1:123/proxy.pac?v=0", 123));
        for url in ["http://127.0.0.1:1234/proxy.pac?v=1", "http://127.0.0.1:123/proxy.pac?v=", "http://127.0.0.1:123/proxy.pac?v=1a",
                    "http://127.0.0.1:123/proxy.pac?v=1&x=2", "http://localhost:123/proxy.pac?v=1"] {
            assert!(!matches_pac(url, 123), "{url}");
        }
    }

    #[test]
    fn legacy_adoption_branches() {
        let ours = PerConn { flags: 5, server: "s".into(), bypass: String::new(), url: "http://127.0.0.1:123/proxy.pac?v=7".into() };
        let backup = || Ok(br#"{"flags":9,"server":"old","bypass":"b","url":"prior"}"#.to_vec());
        let never = || -> std::io::Result<Vec<u8>> { panic!("файл не читается, пока не ясно, что стоит наш адрес") };
        assert_eq!(legacy_decision(&PerConn { flags: 1, ..ours.clone() }, 123, never), Ok(None), "автонастройка выключена");
        assert_eq!(legacy_decision(&ours, 124, never), Ok(None), "чужой порт");
        assert_eq!(legacy_decision(&PerConn { url: "http://127.0.0.1:123/proxy.pac".into(), ..ours.clone() }, 123, never), Ok(None), "нет ?v=");
        assert_eq!(legacy_decision(&ours, 123, backup), Ok(Some(PerConn { flags: 9, server: "old".into(), bypass: "b".into(), url: "prior".into() })));
        assert_eq!(legacy_decision(&ours, 123, || Err(std::io::ErrorKind::NotFound.into())), Ok(None), "нет файла");
        let e = legacy_decision(&ours, 123, || Ok(b"{".to_vec())).unwrap_err();
        assert!(e.starts_with("network-before.json повреждён: ") && e.ends_with(". Настройки прокси Windows не трогаю."), "{e}");
        let e = legacy_decision(&ours, 123, || Err(std::io::ErrorKind::PermissionDenied.into())).unwrap_err();
        assert!(e.starts_with("не удалось прочитать network-before.json: "), "{e}");
    }

    #[test]
    fn address_changes_only_with_content_port_or_someone_elses_edit() {
        let last = Announced { body: "pac".into(), version: 1000 };
        let ours = versioned_url(5, 1000);
        assert_eq!(next_version(None, &ours, 5, "pac", 2000), 2000, "первый раз в этом запуске");
        assert_eq!(next_version(Some(&last), &ours, 5, "pac", 2000), 1000, "ничего не менялось");
        assert_eq!(next_version(Some(&last), &ours, 5, "other pac", 2000), 2000);
        assert_eq!(next_version(Some(&last), &ours, 6, "other port", 2000), 2000);
        assert_eq!(next_version(Some(&last), "http://corp/proxy.pac", 5, "pac", 2000), 2000, "адрес сняли или поменяли");
        assert_eq!(next_version(Some(&last), &ours, 5, "other pac", 1000), 1001, "в ту же миллисекунду");
        assert_eq!(next_version(Some(&last), &ours, 5, "other pac", 10), 1001, "часы перевели назад");
        assert!(matches_pac(&versioned_url(5, chrono::Utc::now().timestamp_millis()), 5));
    }

    /// Подключения в памяти: настоящие настройки прокси Windows тесты не трогают.
    struct Fake {
        entries: RefCell<Result<Vec<String>, String>>,
        conns: RefCell<BTreeMap<String, PerConn>>,
        /// Имя записи, настройки которой Windows не принимает.
        refuses: RefCell<Option<String>>,
    }

    impl Net for Fake {
        fn entries(&self) -> Result<Vec<String>, String> {
            self.entries.borrow().clone()
        }
        fn query(&self, entry: Option<&str>) -> Result<PerConn, String> {
            Ok(self.conn(entry.unwrap_or("")))
        }
        fn set(&self, entry: Option<&str>, p: &PerConn) -> Result<(), String> {
            if entry.is_some() && entry == self.refuses.borrow().as_deref() {
                return Err("отказ".into());
            }
            self.conns.borrow_mut().insert(entry.unwrap_or("").to_string(), p.clone());
            Ok(())
        }
    }

    /// Свои настройки у каждого подключения: пустое имя — по умолчанию.
    fn own(name: &str) -> PerConn {
        match name {
            "" => PerConn { flags: 9, server: "lan-proxy:3128".into(), bypass: "lan".into(), url: String::new() },
            "Office VPN" => PerConn { flags: 5, server: String::new(), bypass: String::new(), url: "http://office.example.com/wpad.dat".into() },
            _ => PerConn { flags: 1, ..Default::default() },
        }
    }

    impl Fake {
        fn new(entries: &[&str]) -> Fake {
            let conns = std::iter::once("").chain(entries.iter().copied()).map(|n| (n.to_string(), own(n))).collect();
            Fake { entries: RefCell::new(Ok(entries.iter().map(|s| s.to_string()).collect())), conns: RefCell::new(conns), refuses: Default::default() }
        }
        fn conn(&self, name: &str) -> PerConn {
            self.conns.borrow().get(name).cloned().unwrap_or_else(|| own(name))
        }
        fn add(&self, name: &str) {
            self.entries.borrow_mut().as_mut().unwrap().push(name.into());
            self.conns.borrow_mut().insert(name.into(), own(name));
        }
    }

    struct Pac {
        dir: tempfile::TempDir,
        ledger: Ledger,
        announced: Option<Announced>,
    }

    impl Pac {
        fn new() -> Pac {
            let dir = tempfile::tempdir().unwrap();
            let ledger = Ledger::at(dir.path().join("owned.json"));
            Pac { dir, ledger, announced: None }
        }
        fn set(&mut self, net: &Fake, on: bool) -> Result<(), String> {
            set_pac(net, &self.ledger, on, 123, "body", &self.dir.path().join("network-before.json"), &mut self.announced)
        }
        fn pick_up(&self, net: &Fake) -> Result<bool, String> {
            let version = self.announced.as_ref().unwrap().version;
            pick_up(net, &self.ledger, 123, version, &self.dir.path().join("network-before.json"))
        }
    }

    #[test]
    fn every_connection_gets_the_pac_and_its_own_settings_back() {
        let (net, mut pac) = (Fake::new(&["Office VPN", "PPPoE"]), Pac::new());
        pac.set(&net, true).unwrap();
        for name in ["", "Office VPN", "PPPoE"] {
            let now = net.conn(name);
            assert!(ours(&now, 123), "{name}: {now:?}");
            assert_eq!((now.server, now.bypass), (own(name).server, own(name).bypass), "{name}");
        }
        assert_eq!(pac.ledger.keys(&PacStore).unwrap(), ["pac", "pac:Office VPN", "pac:PPPoE"]);
        assert!(all_ours(&net, 123) && !displaced(&net, &pac.ledger));
        pac.set(&net, false).unwrap();
        for name in ["", "Office VPN", "PPPoE"] {
            assert_eq!(net.conn(name), own(name), "{name}");
        }
        assert!(!any_ours(&net, 123) && pac.ledger.entries().unwrap().is_empty());
    }

    #[test]
    fn a_new_connection_is_picked_up_and_a_replaced_one_is_left_alone() {
        let (net, mut pac) = (Fake::new(&[]), Pac::new());
        pac.set(&net, true).unwrap();
        assert_eq!(pac.pick_up(&net), Ok(false));
        net.set(None, &own("")).unwrap(); // адрес по умолчанию кто-то снял
        net.add("Office VPN");
        assert!(!all_ours(&net, 123), "новое подключение пока идёт мимо");
        assert_eq!(pac.pick_up(&net), Ok(true));
        assert!(ours(&net.conn("Office VPN"), 123));
        assert_eq!(net.conn(""), own(""), "снятое кем-то здесь не возвращается");
        assert!(displaced(&net, &pac.ledger));
        pac.set(&net, false).unwrap();
        assert_eq!(net.conn("Office VPN"), own("Office VPN"));
    }

    #[test]
    fn somebody_removing_or_replacing_our_address_is_noticed() {
        let (net, mut pac) = (Fake::new(&["PPPoE"]), Pac::new());
        assert!(!displaced(&net, &pac.ledger), "ничего не ставили");
        pac.set(&net, true).unwrap();
        let ours_now = net.conn("PPPoE");
        for theirs in [PerConn { url: "http://other.example.com/p".into(), ..ours_now.clone() }, PerConn { flags: 1, ..ours_now.clone() }] {
            net.set(Some("PPPoE"), &theirs).unwrap();
            assert!(displaced(&net, &pac.ledger) && !all_ours(&net, 123), "{theirs:?}");
        }
        assert!(any_ours(&net, 123), "у подключения по умолчанию наш адрес: его должен кто-то отдавать");
        // ручной прокси рядом с нашим сценарием его не снимает
        net.set(Some("PPPoE"), &PerConn { flags: 7, server: "x:1".into(), ..ours_now }).unwrap();
        assert!(!displaced(&net, &pac.ledger));
    }

    #[test]
    fn a_removed_entry_is_forgotten_and_a_refused_one_does_not_stop_the_rest() {
        let (net, mut pac) = (Fake::new(&["Office VPN", "PPPoE"]), Pac::new());
        net.refuses.replace(Some("Office VPN".into()));
        let e = pac.set(&net, true).unwrap_err();
        assert!(e.starts_with("подключение «Office VPN»: "), "{e}");
        assert!(ours(&net.conn(""), 123) && ours(&net.conn("PPPoE"), 123));
        net.refuses.replace(None);
        // PPPoE удалили из телефонной книги: его записи больше нет, и писать туда нечего
        let _ = net.entries.replace(Ok(vec!["Office VPN".into()]));
        pac.set(&net, false).unwrap();
        assert!(pac.ledger.entries().unwrap().is_empty(), "{:?}", pac.ledger.entries());
        assert_eq!(net.conn(""), own(""));
        assert!(ours(&net.conn("PPPoE"), 123));
    }

    #[test]
    fn an_unreadable_phonebook_still_releases_what_was_set() {
        let (net, mut pac) = (Fake::new(&["PPPoE"]), Pac::new());
        pac.set(&net, true).unwrap();
        let _ = net.entries.replace(Err("телефонная книга не читается".into()));
        assert_eq!(pac.set(&net, false), Err("телефонная книга не читается".into()));
        assert_eq!((net.conn(""), net.conn("PPPoE")), (own(""), own("PPPoE")));
    }

    #[test]
    fn a_lost_ledger_does_not_make_our_address_the_original() {
        let left = PerConn { flags: 5, server: "s".into(), bypass: "b".into(), url: versioned_url(123, 7) };
        for on_first in [true, false] {
            let (net, mut pac) = (Fake::new(&["PPPoE"]), Pac::new());
            net.set(None, &left).unwrap();
            net.set(Some("PPPoE"), &left).unwrap();
            if on_first {
                pac.set(&net, true).unwrap();
            }
            pac.set(&net, false).unwrap();
            for name in ["", "PPPoE"] {
                assert_eq!(net.conn(name), PerConn { flags: 1, url: String::new(), ..left.clone() }, "{name} {on_first}");
            }
        }
    }
}
