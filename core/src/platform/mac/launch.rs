//! Запуск и закрытие программ (WP3).

pub fn close_app(id: &str) -> Result<(), String> {
    todo!("WP3")
}
pub fn restart_app(id: &str) -> Result<String, String> {
    todo!("WP3")
}
pub fn launch_app(id: &str) -> Result<String, String> {
    todo!("WP3")
}
pub fn open_path(p: &std::path::Path) {
    todo!("WP3")
}
/// Окна консоли на macOS не бывает.
pub fn hide_console(_command: &mut std::process::Command) {}
