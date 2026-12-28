//! Однократный запуск после входа (WP1): свой LaunchAgent. Без `launchctl bootstrap` — иначе он запустился бы сразу.

#[path = "plist.rs"]
mod logic;

pub fn keep_run_once(needed: bool) -> Result<(), String> {
    let path = logic::path(&crate::config::home_dir());
    let fail = |e: std::io::Error| format!("не удалось изменить {}: {e}", path.display());
    if !needed {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        };
    }
    let exe = std::env::current_exe().map_err(fail)?;
    let exe = exe.to_str().ok_or("путь к программе записан не в UTF-8")?;
    let text = logic::plist(&logic::arguments(exe));
    if std::fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    crate::owned::write_atomic(&path, text.as_bytes())
}
