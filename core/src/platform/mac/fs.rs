//! Файлы и диск (WP2).

use std::path::Path;

/// Атомарная замена с правами прежнего файла.
pub fn replace_file(new: &Path, old: &Path) -> std::io::Result<()> {
    if let Ok(m) = std::fs::metadata(old) {
        std::fs::set_permissions(new, m.permissions())?;
    }
    std::fs::rename(new, old)
}
pub fn free_space(dir: &Path) -> Option<u64> {
    todo!("WP2")
}
