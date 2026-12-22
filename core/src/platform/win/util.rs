//! Общее для обращений к Windows: строки и COM.

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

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
