//! Нужное установщикам (WP3).

use std::path::Path;

pub fn file_signer(path: &Path) -> Result<String, String> {
    todo!("WP3")
}
pub fn kill_tree(pid: u32) {
    todo!("WP3")
}
/// Установка в /Applications не требует повышения прав у администратора.
pub fn elevates_as_self() -> bool {
    false
}
pub fn run_elevated(_program: &Path, _args: &[String], _dir: &Path) -> std::io::Result<u32> {
    Err(std::io::ErrorKind::Unsupported.into())
}
