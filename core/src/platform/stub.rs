//! Заглушки для других систем: та же логика учёта на значениях в памяти.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

static ENV: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static PAC: Mutex<String> = Mutex::new(String::new());

fn with_env<T>(f: impl FnOnce(&mut HashMap<String, String>) -> T) -> T {
    let mut g = ENV.lock().unwrap();
    f(g.get_or_insert_with(HashMap::new))
}
pub fn pac_active(port: u16) -> bool {
    *PAC.lock().unwrap() == format!("http://127.0.0.1:{port}/proxy.pac")
}
pub fn keep_run_once(_needed: bool) -> Result<(), String> {
    Ok(())
}
pub fn pac_announced(port: u16) -> bool {
    pac_active(port)
}
pub fn pac_leftover(_port: u16) -> bool {
    false
}
/// Проверки изображают VPN переменной окружения.
pub fn pac_overridden(port: u16) -> bool {
    std::env::var_os("AIROUTE_FAKE_VPN").is_some() && pac_active(port)
}
pub fn pac_displaced() -> bool {
    false
}
pub fn pac_pick_up(_port: u16) -> Result<bool, String> {
    Ok(false)
}
pub fn watch_proxy_settings(_on_change: impl Fn() + Send + 'static) {}
pub fn try_protect(s: &str) -> Result<String, String> {
    Ok(s.to_string())
}
pub fn unprotect(s: &str) -> String {
    // так проверки изображают отказ Связки ключей
    if s.starts_with("dpapi:refused") {
        return String::new();
    }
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
pub fn set_system_pac(on: bool, port: u16, _body: &str) -> Result<(), String> {
    let l = crate::owned::Ledger::standard();
    if on {
        l.apply(&PacStore, "pac", &format!("http://127.0.0.1:{port}/proxy.pac"))
    } else {
        l.release(&PacStore, "pac").map(|_| ())
    }
}
pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
    Ok(with_env(|e| e.get(n).cloned()))
}
pub fn machine_env(_: &str) -> Option<String> {
    None
}
pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
    with_env(|e| match v {
        Some(v) => e.insert(n.into(), v.into()),
        None => e.remove(n),
    });
    Ok(())
}
pub fn get_user_path() -> Result<String, String> {
    Ok(with_env(|e| e.get("Path").cloned().unwrap_or_default()))
}
pub fn set_user_path(v: &str) -> Result<(), String> {
    set_user_env_opt("Path", (!v.is_empty()).then_some(v))
}
pub fn expand_vars(s: &str) -> String {
    s.to_string()
}
pub(crate) struct EnvBatch;
pub(crate) fn env_batch() -> EnvBatch {
    EnvBatch
}
pub(crate) fn flush_env_notify(_max: Duration) {}
pub fn close_app(_id: &str) -> Result<(), String> {
    Ok(())
}
pub fn restart_app(_id: &str) -> Result<String, String> {
    Ok("перезапуск есть только в Windows".into())
}
pub fn running_apps() -> std::collections::HashSet<&'static str> {
    Default::default()
}
pub fn app_starts(_app: &super::KnownApp) -> Vec<i64> {
    vec![]
}
pub fn process_starts(_wanted: impl Fn(&str) -> bool) -> Vec<i64> {
    vec![]
}
pub fn package_registered(_id: &str) -> bool {
    false
}
pub fn wait_own_copies(_wait: Duration) -> bool {
    true
}
pub fn wait_copies(_exe: &std::path::Path, _wait: Duration) -> bool {
    true
}
pub fn watch_signals(_f: impl Fn(super::Signal) + Send + Sync + 'static) {}
pub fn ai_running() -> bool {
    false
}
pub fn open_path(_p: &std::path::Path) {}
pub fn hide_console(_command: &mut std::process::Command) {}
pub fn file_signer(_path: &std::path::Path) -> Result<String, String> {
    Err("подписи проверяются только в Windows".into())
}
pub fn free_space(_dir: &std::path::Path) -> Option<u64> {
    None
}
pub fn kill_tree(_pid: u32) {}
pub fn elevates_as_self() -> bool {
    false
}
pub fn run_elevated(_program: &std::path::Path, _args: &[String], _dir: &std::path::Path) -> std::io::Result<u32> {
    Err(std::io::ErrorKind::Unsupported.into())
}
pub fn awake_ms() -> u64 {
    static BORN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    BORN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}
pub fn machine_path() -> String {
    String::new()
}
pub fn process_images(_wanted: impl Fn(&str) -> bool) -> Vec<String> {
    Vec::new()
}
pub fn replace_file(new: &std::path::Path, old: &std::path::Path) -> std::io::Result<()> {
    if let Ok(m) = std::fs::metadata(old) {
        std::fs::set_permissions(new, m.permissions())?;
    }
    std::fs::rename(new, old)
}
pub fn launch_app(_id: &str) -> Result<String, String> {
    Ok("запуск есть только в Windows".into())
}
pub fn app_icon_png(_id: &str) -> Option<Vec<u8>> {
    None
}
pub fn installed_apps() -> HashMap<String, bool> {
    super::APPS.iter().map(|a| (a.id.to_string(), false)).collect()
}

// Заморозка и завершение сеанса: в подмене ни один настоящий процесс не виден и не трогается.

pub fn install_dirs(_app: &super::KnownApp) -> Vec<std::path::PathBuf> {
    Vec::new()
}
pub fn end_with_us(_child: &std::process::Child) -> Result<(), String> {
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Fake,
}
impl Method {
    pub fn detect() -> Method {
        Method::Fake
    }
}
pub struct Held(());
impl Held {
    pub fn thaw(self) {}
    pub fn gone(&self) -> bool {
        true
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Gone,
    NotOurs,
    Debugged,
    Failed(String),
}
pub fn hold(_pid: u32, _created: i64, _method: Method, _check: impl FnOnce(&str, Option<&str>) -> bool) -> Result<Held, Refusal> {
    Err(Refusal::Gone)
}
#[derive(Default)]
pub struct Scanner;
impl Scanner {
    pub fn scan(&mut self) -> Vec<crate::freeze::rules::Seen> {
        Vec::new()
    }
}
pub fn system_dir() -> String {
    String::new()
}
pub struct Watched(());
impl Watched {
    pub fn open(_pid: u32) -> Option<Watched> {
        None
    }
    pub fn ends_within(&self, _wait: Duration) -> bool {
        true
    }
    pub fn exit_code(&self) -> Option<u32> {
        None
    }
    pub fn kill(&self) {}
    pub fn image(&self) -> String {
        String::new()
    }
}
pub fn creation_time(_pid: u32) -> Option<i64> {
    None
}
pub fn ask_first_at_shutdown() {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    Asked,
    Cancelled,
    Ending,
}
pub const GUARD_NAME: &str = "AIRouteGuard";
pub fn on_session(_f: impl Fn(SessionEnd) + Send + Sync + 'static) {}
