//! Всё, что зависит от Windows. На других системах — заглушки для проверки.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod stub {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static ENV: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    static PAC: Mutex<String> = Mutex::new(String::new());

    fn with_env<T>(f: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
        let mut g = ENV.lock().unwrap();
        f(g.get_or_insert_with(HashMap::new))
    }
    pub fn pac_active(port: u16) -> bool {
        *PAC.lock().unwrap() == format!("http://127.0.0.1:{port}/proxy.pac")
    }
    pub fn try_protect(s: &str) -> Result<String, String> {
        Ok(s.to_string())
    }
    pub fn unprotect(s: &str) -> String {
        s.to_string()
    }
    /// Системный прокси «Windows» в памяти: проверка той же логики учёта, что и в Windows.
    pub struct PacStore;
    impl crate::owned::Store for PacStore {
        fn ns(&self) -> String {
            "windows".into()
        }
        fn get(&self, _key: &str) -> Result<Option<String>, String> {
            let p = PAC.lock().unwrap();
            Ok(Some(p.clone()))
        }
        fn set(&self, _key: &str, v: Option<&str>) -> Result<(), String> {
            *PAC.lock().unwrap() = v.unwrap_or("").to_string();
            Ok(())
        }
    }
    pub fn set_system_pac(on: bool, port: u16) -> Result<(), String> {
        let l = crate::owned::Ledger::standard();
        if on {
            l.apply(&PacStore, "pac", &format!("http://127.0.0.1:{port}/proxy.pac"), false)
        } else {
            l.release(&PacStore, "pac").map(|_| ())
        }
    }
    pub fn restore_network(_port: u16) -> Result<String, String> {
        match crate::owned::Ledger::standard().release(&PacStore, "pac")? {
            crate::owned::Released::Restored => Ok("Прежние настройки прокси Windows возвращены.".into()),
            crate::owned::Released::KeptUserValue => Ok("Настройки прокси Windows поменяли после AIRoute — оставил их как есть.".into()),
            crate::owned::Released::NotOurs => Ok("AIRoute не менял настройки прокси Windows.".into()),
        }
    }
    pub fn system_pac_state() -> bool {
        PAC.lock().unwrap().contains("/proxy.pac")
    }
    pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
        Ok(with_env(|e| e.get(n).cloned()))
    }
    pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
        with_env(|e| match v {
            Some(v) => e.insert(n.into(), v.into()),
            None => e.remove(n),
        });
        Ok(())
    }
    pub fn get_user_env(n: &str) -> String {
        with_env(|e| e.get(n).cloned().unwrap_or_default())
    }
    pub fn set_user_env(n: &str, v: &str) -> Result<(), String> {
        with_env(|e| if v.is_empty() { e.remove(n) } else { e.insert(n.into(), v.into()) });
        Ok(())
    }
    pub fn get_user_path() -> String {
        get_user_env("Path")
    }
    pub fn set_user_path(v: &str) -> Result<(), String> {
        set_user_env("Path", v)
    }
    pub fn expand_vars(s: &str) -> String {
        s.to_string()
    }
    pub fn restart_app(_id: &str) -> Result<String, String> {
        Ok("перезапуск есть только в Windows".into())
    }
    pub fn app_running(_id: &str) -> bool {
        false
    }
    pub fn running_apps() -> std::collections::HashSet<&'static str> {
        Default::default()
    }
    pub fn wait_own_copies(_wait: std::time::Duration) -> bool {
        true
    }
    pub fn open_path(_p: &std::path::Path) {}
    pub fn launch_app(_id: &str) -> Result<String, String> {
        Ok("запуск есть только в Windows".into())
    }
    pub fn app_icon_png(_id: &str) -> Option<Vec<u8>> {
        None
    }
    pub fn installed_apps() -> HashMap<String, bool> {
        super::APPS.iter().map(|a| (a.id.to_string(), false)).collect()
    }
}
#[cfg(not(windows))]
pub use stub::*;

pub struct KnownApp {
    pub id: &'static str,
    pub name: &'static str,
    /// Имена процессов: первое основное, остальные для старых и переименованных версий.
    pub exes: &'static [&'static str],
    pub stub: &'static str,
    pub start_name: &'static str,
    /// Части имени пакета Microsoft Store, где лежит логотип (по порядку).
    pub appx: &'static [&'static str],
}

pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exes: &["claude.exe"], stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_name: "Claude", appx: &["Claude"] },
    // С июля 2026 ChatGPT и Codex — одно приложение «ChatGPT» (пакет OpenAI.Codex, процесс ChatGPT.exe).
    // Старая отдельная версия называется «ChatGPT Classic» (пакет OpenAI.ChatGPT-Desktop).
    KnownApp { id: "chatgpt", name: "ChatGPT", exes: &["ChatGPT.exe", "ChatGPT Classic.exe", "Codex.exe"], stub: "", start_name: "ChatGPT", appx: &["OpenAI.Codex", "OpenAI.ChatGPT"] },
    KnownApp { id: "antigravity", name: "Antigravity", exes: &["Antigravity.exe"], stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_name: "Antigravity", appx: &["Antigravity"] },
    KnownApp { id: "cursor", name: "Cursor", exes: &["Cursor.exe"], stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_name: "Cursor", appx: &["Cursor"] },
];

/// Переменные окружения пользователя как хранилище для учёта настроек.
pub struct EnvStore;

impl crate::owned::Store for EnvStore {
    fn ns(&self) -> String {
        "env".into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        get_user_env_opt(key)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        set_user_env_opt(key, v)
    }
}
