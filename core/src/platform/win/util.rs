//! Общее для обращений к Windows: строки и COM.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

/// Ставит готовый временный файл на место прежнего, оставляя тому права доступа и атрибуты.
pub fn replace_file(new: &Path, old: &Path) -> std::io::Result<()> {
    if !old.exists() {
        return std::fs::rename(new, old);
    }
    let path = |p: &Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let (old_w, new_w) = (path(old), path(new));
    // SAFETY: обе строки кончаются нулём и живут до конца вызова
    let replaced = unsafe { ReplaceFileW(PCWSTR(old_w.as_ptr()), PCWSTR(new_w.as_ptr()), PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None) };
    after_replace(replaced.map_err(|e| std::io::Error::other(e.to_string())), new, old)
}

/// Windows могла убрать прежний файл, а новый на его место не поставить (ERROR_UNABLE_TO_MOVE_REPLACEMENT): тогда он
/// ставится переименованием.
fn after_replace(replaced: std::io::Result<()>, new: &Path, old: &Path) -> std::io::Result<()> {
    match replaced {
        Err(_) if !old.exists() => std::fs::rename(new, old),
        done => done,
    }
}

/// Строка UTF-16 с нулём в конце.
pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Строка из буфера UTF-16: до первого нуля или целиком.
pub(super) fn from_wide(w: &[u16]) -> String {
    String::from_utf16_lossy(w.split(|&c| c == 0).next().unwrap_or_default())
}

/// COM в текущем потоке на время жизни значения.
struct Com;

impl Com {
    fn new() -> Option<Com> {
        // SAFETY: парный CoUninitialize стоит в Drop того же потока
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok().then_some(Com)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: значение есть только после удачной инициализации
        unsafe { CoUninitialize() }
    }
}

/// Оболочка и WinRT — в отдельном потоке: вызывающий мог уже выбрать другую модель COM.
/// Объекты COM наружу не выходят. None — COM не запустился или вызов упал.
pub(super) fn on_com_thread<T: Send>(f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        s.spawn(|| {
            let _com = Com::new()?;
            Some(f())
        })
        .join()
        .ok()
        .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: если Windows убрала прежний файл, а новый поставить не смогла, пропадали оба, а с ними чужие настройки.
    #[test]
    fn the_new_text_survives_a_replace_that_lost_the_old_file() {
        let d = tempfile::tempdir().unwrap();
        let (new, old) = (d.path().join("new"), d.path().join("settings.json"));
        let refused = || Err(std::io::Error::other("1176"));
        std::fs::write(&new, "2").unwrap();
        after_replace(refused(), &new, &old).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "2");
        // прежний на месте — это обычный отказ
        std::fs::write(&new, "3").unwrap();
        assert!(after_replace(refused(), &new, &old).is_err());
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "2");
    }
}
