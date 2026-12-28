//! Переменные окружения пользователя: launchd и файлы оболочки (WP2).
//! Переменные launchd видят только программы, запущенные после изменения, и они не переживают перезагрузку.

#[path = "env_logic.rs"]
mod logic;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn launchctl(args: &[String]) -> Result<String, String> {
    let out = Command::new("/bin/launchctl").args(args).stdin(Stdio::null()).output().map_err(|e| format!("не удалось запустить launchctl: {e}"))?;
    if !out.status.success() {
        return Err(format!("launchctl отказал: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|_| "значение переменной записано не в UTF-8".into())
}

pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
    logic::check_name(n)?;
    launchctl(&logic::get_args(n)).map(|out| logic::parse_getenv(&out))
}

pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
    logic::check_name(n)?;
    launchctl(&logic::set_args(n, v)).map(drop)
}

fn zprofile() -> PathBuf {
    crate::config::home_dir().join(".zprofile")
}

fn profile_text() -> Result<String, String> {
    match std::fs::read_to_string(zprofile()) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other.map_err(|e| format!("не удалось прочитать ~/.zprofile: {e}")),
    }
}

/// Только то, что добавил сам AIRoute: общего хранилища PATH пользователя в macOS нет.
pub fn get_user_path() -> Result<String, String> {
    logic::read_path(&profile_text()?)
}

pub fn set_user_path(v: &str) -> Result<(), String> {
    let old = profile_text()?;
    let new = logic::write_path(&old, v)?;
    if new == old {
        return Ok(());
    }
    crate::owned::write_foreign(&zprofile(), new.as_bytes())
}

/// `%X%` — запись только Windows.
pub fn expand_vars(s: &str) -> String {
    s.to_string()
}

/// Общих для компьютера переменных в macOS нет.
pub fn machine_env(_name: &str) -> Option<String> {
    None
}

pub fn machine_path() -> String {
    let mut extra: Vec<PathBuf> = std::fs::read_dir("/etc/paths.d").into_iter().flatten().filter_map(Result::ok).map(|e| e.path()).collect();
    extra.sort();
    let files: Vec<String> = std::iter::once(PathBuf::from("/etc/paths")).chain(extra).filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    logic::join_paths(&files)
}

/// launchd о переменах извещать не нужно: объединять и ждать нечего.
pub(crate) struct EnvBatch;
pub(crate) fn env_batch() -> EnvBatch {
    EnvBatch
}
pub(crate) fn flush_env_notify(_max: Duration) {}
