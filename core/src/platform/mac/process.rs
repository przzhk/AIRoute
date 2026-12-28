//! Список процессов (WP3). Времена запуска — FILETIME (`platform::filetime`).

use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

use crate::platform::KnownApp;

/// Строка снимка процессов; отсюда же берёт заморозка (WP4).
pub(crate) struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub uid: u32,
    /// FILETIME.
    pub created: i64,
    pub image: String,
    /// Есть управляющий терминал: такие процессы не замораживаем.
    pub tty: bool,
}
pub(crate) fn table() -> Vec<Proc> {
    todo!("WP3")
}

pub fn running_apps() -> HashSet<&'static str> {
    todo!("WP3")
}
pub fn ai_running() -> bool {
    todo!("WP3")
}
pub fn app_starts(app: &KnownApp) -> Vec<i64> {
    todo!("WP3")
}
pub fn process_starts(wanted: impl Fn(&str) -> bool) -> Vec<i64> {
    todo!("WP3")
}
pub fn wait_own_copies(wait: Duration) -> bool {
    todo!("WP3")
}
pub fn wait_copies(exe: &Path, wait: Duration) -> bool {
    todo!("WP3")
}
