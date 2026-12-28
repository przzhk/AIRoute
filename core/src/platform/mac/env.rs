//! Переменные окружения пользователя: launchd и файлы оболочки (WP2).

use std::time::Duration;

pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
    todo!("WP2")
}
pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
    todo!("WP2")
}
pub fn get_user_path() -> Result<String, String> {
    todo!("WP2")
}
pub fn set_user_path(v: &str) -> Result<(), String> {
    todo!("WP2")
}
/// `%X%` — запись только Windows.
pub fn expand_vars(s: &str) -> String {
    s.to_string()
}
pub fn machine_env(name: &str) -> Option<String> {
    todo!("WP2")
}
pub fn machine_path() -> String {
    todo!("WP2")
}
pub(crate) struct EnvBatch;
pub(crate) fn env_batch() -> EnvBatch {
    todo!("WP2")
}
pub(crate) fn flush_env_notify(max: Duration) {
    todo!("WP2")
}
