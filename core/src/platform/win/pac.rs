//! Системный прокси Windows: автонастройка (PAC) через WinINet, только подключение по умолчанию.

use super::util::wide;
use crate::owned::{Ledger, Store};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use windows::core::{Owned, PWSTR};
use windows::Win32::Foundation::HGLOBAL;
use windows::Win32::Networking::WinInet::{
    InternetQueryOptionW, InternetSetOptionW, INTERNET_OPTION_PER_CONNECTION_OPTION, INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED,
    INTERNET_PER_CONN, INTERNET_PER_CONN_AUTOCONFIG_URL, INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_OPTIONW, INTERNET_PER_CONN_OPTIONW_0,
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

fn option_list(options: &mut [INTERNET_PER_CONN_OPTIONW]) -> INTERNET_PER_CONN_OPTION_LISTW {
    INTERNET_PER_CONN_OPTION_LISTW {
        dwSize: std::mem::size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
        pszConnection: PWSTR::null(),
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

fn query_per_conn() -> Option<PerConn> {
    // флаги запрашиваются как FLAGS, а не FLAGS_UI: так их читали всегда, и так они лежат в учёте
    let mut options = [INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_PROXY_SERVER, INTERNET_PER_CONN_PROXY_BYPASS, INTERNET_PER_CONN_AUTOCONFIG_URL]
        .map(|o| option(o, Default::default()));
    let mut list = option_list(&mut options);
    let mut size = list.dwSize;
    // SAFETY: список указывает на options, строки из ответа освобождает take_string
    unsafe {
        InternetQueryOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some((&raw mut list).cast::<c_void>()), &mut size).ok()?;
        let [flags, server, bypass, url] = options.map(|o| o.Value);
        Some(PerConn { flags: flags.dwValue, server: take_string(server.pszValue), bypass: take_string(bypass.pszValue), url: take_string(url.pszValue) })
    }
}

fn set_per_conn(p: &PerConn) -> Result<(), String> {
    let (mut server, mut bypass, mut url) = (wide(&p.server), wide(&p.bypass), wide(&p.url));
    // пустое значение передаётся пустым указателем: так Windows его убирает
    let text = |w: &mut Vec<u16>| INTERNET_PER_CONN_OPTIONW_0 { pszValue: PWSTR(if w.len() > 1 { w.as_mut_ptr() } else { std::ptr::null_mut() }) };
    let mut options = [
        option(INTERNET_PER_CONN_FLAGS, INTERNET_PER_CONN_OPTIONW_0 { dwValue: p.flags }),
        option(INTERNET_PER_CONN_PROXY_SERVER, text(&mut server)),
        option(INTERNET_PER_CONN_PROXY_BYPASS, text(&mut bypass)),
        option(INTERNET_PER_CONN_AUTOCONFIG_URL, text(&mut url)),
    ];
    let list = option_list(&mut options);
    // SAFETY: список и строки живут до конца вызовов
    unsafe {
        InternetSetOptionW(None, INTERNET_OPTION_PER_CONNECTION_OPTION, Some((&raw const list).cast::<c_void>()), list.dwSize)
            .map_err(|_| "Windows не приняла настройки прокси")?;
        InternetSetOptionW(None, INTERNET_OPTION_SETTINGS_CHANGED, None, 0)
            .and_then(|()| InternetSetOptionW(None, INTERNET_OPTION_REFRESH, None, 0))
            .map_err(|_| "Windows приняла настройки прокси, но не обновила их у программ")?;
    }
    // проверяем, что Windows действительно применила то, что просили
    let now = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows после изменения")?;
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

/// Системный прокси Windows (настройки WinINet) как хранилище для учёта.
/// Значение — JSON всех четырёх параметров: флаги, сервер, исключения и адрес автонастройки.
pub struct PacStore;

impl Store for PacStore {
    fn ns(&self) -> String {
        "windows".into()
    }
    fn get(&self, _key: &str) -> Result<Option<String>, String> {
        let cur = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows")?;
        json(&cur).map(Some)
    }
    fn set(&self, _key: &str, v: Option<&str>) -> Result<(), String> {
        let p = match v {
            Some(t) => parse(t).map_err(|e| format!("сохранённые настройки прокси Windows не читаются: {e}"))?,
            None => PerConn { flags: PROXY_TYPE_DIRECT, ..Default::default() },
        };
        set_per_conn(&p)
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

pub fn pac_active(port: u16) -> bool {
    query_per_conn().is_some_and(|p| p.flags & PROXY_TYPE_AUTO_PROXY_URL != 0 && matches_pac(&p.url, port))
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

/// Перенос из версий до 2.1.2: исходные настройки лежали в network-before.json.
/// Берём их, только если сейчас стоит автонастройка AIRoute с его же портом.
fn adopt_legacy(l: &Ledger, port: u16) -> Result<(), String> {
    if l.has(&PacStore, "pac")? {
        return Ok(());
    }
    let Some(cur) = query_per_conn() else { return Ok(()) };
    let Some(original) = legacy_decision(&cur, port, || std::fs::read(backup_path()))? else { return Ok(()) };
    l.adopt(&PacStore, "pac", Some(&json(&original)?), &json(&cur)?)?;
    let _ = std::fs::remove_file(backup_path());
    Ok(())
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

/// `body` — файл автонастройки, который сейчас отдаёт релей.
pub fn set_system_pac(on: bool, port: u16, body: &str) -> Result<(), String> {
    let l = Ledger::standard();
    adopt_legacy(&l, port)?;
    if !on {
        return l.release(&PacStore, "pac").map(|_| ());
    }
    let cur = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows")?;
    let mut announced = ANNOUNCED.lock().unwrap_or_else(|e| e.into_inner());
    let version = next_version(announced.as_ref(), &cur.url, port, body, chrono::Utc::now().timestamp_millis());
    let want = PerConn { flags: PROXY_TYPE_DIRECT | PROXY_TYPE_AUTO_PROXY_URL, server: cur.server, bypass: cur.bypass, url: versioned_url(port, version) };
    l.apply(&PacStore, "pac", &json(&want)?, false)?;
    *announced = Some(Announced { body: body.to_string(), version });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        use crate::owned::{Ledger, Released};
        use std::cell::RefCell;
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
        ledger.apply(&state, "pac", r#"{"flags":5,"server":"old","bypass":"old","url":"ours"}"#, false).unwrap();
        state.0.replace(r#"{"flags":7,"server":"edited","bypass":"edited","url":"ours"}"#.into());
        assert!(ledger.apply(&state, "pac", r#"{"flags":5,"server":"edited","bypass":"edited","url":"failed"}"#, false).is_err());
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
}
