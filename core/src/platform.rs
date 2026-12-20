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
    pub fn protect(s: &str) -> String {
        s.to_string()
    }
    pub fn unprotect(s: &str) -> String {
        s.to_string()
    }
    pub fn set_system_pac(on: bool, port: u16) -> Result<(), String> {
        *PAC.lock().unwrap() = if on { format!("http://127.0.0.1:{port}/proxy.pac") } else { String::new() };
        Ok(())
    }
    pub fn restore_network() -> Result<String, String> {
        PAC.lock().unwrap().clear();
        Ok("Прежних настроек не нашлось.".into())
    }
    pub fn system_pac_state() -> bool {
        !PAC.lock().unwrap().is_empty()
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
    pub fn open_path(_p: &std::path::Path) {}
    pub fn launch_app(_id: &str) -> Result<String, String> {
        Ok("запуск есть только в Windows".into())
    }
    pub fn app_icon_png(_id: &str) -> Option<Vec<u8>> {
        None
    }
}
#[cfg(not(windows))]
pub use stub::*;

pub struct KnownApp {
    pub id: &'static str,
    pub name: &'static str,
    pub exe: &'static str,
    pub stub: &'static str,
    pub start_name: &'static str,
}

pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exe: "claude.exe", stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_name: "Claude" },
    KnownApp { id: "chatgpt", name: "ChatGPT", exe: "ChatGPT.exe", stub: "", start_name: "ChatGPT" },
    KnownApp { id: "codex", name: "Codex", exe: "Codex.exe", stub: "", start_name: "Codex" },
    KnownApp { id: "antigravity", name: "Antigravity", exe: "Antigravity.exe", stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_name: "Antigravity" },
    KnownApp { id: "cursor", name: "Cursor", exe: "Cursor.exe", stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_name: "Cursor" },
];

/// Переменные HTTP(S)_PROXY для всех программ пользователя.
pub fn set_env_vars(on: bool, port: u16) -> Result<(), String> {
    let url = crate::config::relay_url(port);
    if on {
        for (n, v) in [("HTTPS_PROXY", url.as_str()), ("HTTP_PROXY", url.as_str()), ("NO_PROXY", crate::config::NO_PROXY_LIST)] {
            set_user_env(n, v).map_err(|e| format!("не удалось записать переменную {n}: {e}"))?;
        }
        return Ok(());
    }
    for n in ["HTTPS_PROXY", "HTTP_PROXY"] {
        if get_user_env(n).starts_with("http://127.0.0.1:") {
            set_user_env(n, "")?;
        }
    }
    if get_user_env("NO_PROXY") == crate::config::NO_PROXY_LIST && get_user_env("HTTPS_PROXY").is_empty() {
        set_user_env("NO_PROXY", "")?;
    }
    Ok(())
}
