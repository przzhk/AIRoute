//! Файлы и диск (WP2).

use std::path::Path;

/// Атомарная замена с правами прежнего файла.
pub fn replace_file(new: &Path, old: &Path) -> std::io::Result<()> {
    if let Ok(m) = std::fs::metadata(old) {
        std::fs::set_permissions(new, m.permissions())?;
    }
    std::fs::rename(new, old)
}
/// Свободно для этого пользователя на диске папки.
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(dir.as_os_str())).ok()?;
    // SAFETY: строка с нулём в конце, структуру заполняет система
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(dir.as_ptr(), &mut s) == 0).then(|| u64::from(s.f_bavail) * s.f_frsize as u64)
    }
}
