//! Что запомнить о главном окне перед выгрузкой, чтобы новое встало туда же и открылось на том же разделе.

use tauri::WebviewWindow;

#[derive(Default, Clone, Debug)]
pub(crate) struct Memory {
    /// Где и какого размера окно, когда оно не развёрнуто: так, как это хранит сама Windows.
    pub(crate) normal: Option<[i32; 4]>,
    pub(crate) maximized: bool,
    /// Раздел из адреса страницы («apps» в index.html#apps).
    pub(crate) section: Option<String>,
}

impl Memory {
    pub(crate) const NEW: Memory = Memory { normal: None, maximized: false, section: None };
}

/// Раздел из адреса. Берётся только простое слово: адрес нового окна собирается из него.
fn section(fragment: Option<&str>) -> Option<String> {
    fragment.filter(|f| !f.is_empty() && f.len() <= 32 && f.bytes().all(|b| b.is_ascii_lowercase())).map(str::to_string)
}

pub(crate) fn remember(w: &WebviewWindow) -> Memory {
    let (normal, maximized) = match hwnd(w).and_then(win::read) {
        Some((normal, maximized)) => (Some(normal), maximized),
        None => (None, false),
    };
    Memory { normal, maximized, section: section(w.url().ok().as_ref().and_then(|url| url.fragment())) }
}

/// Поставить ещё не показанное окно на прежнее место. Только в потоке окна.
pub(crate) fn apply(w: &WebviewWindow, memory: &Memory) {
    let (Some(normal), Some(hwnd)) = (memory.normal, hwnd(w)) else { return };
    win::place(hwnd, normal);
    if memory.maximized {
        let _ = w.maximize();
    }
}

fn hwnd(w: &WebviewWindow) -> Option<isize> {
    #[cfg(windows)]
    return w.hwnd().ok().map(|h| h.0 as isize);
    #[cfg(not(windows))]
    {
        let _ = w;
        None
    }
}

#[cfg(windows)]
mod win {
    /// WINDOWPLACEMENT из winuser.h.
    #[repr(C)]
    #[derive(Default)]
    struct Placement {
        length: u32,
        flags: u32,
        show: u32,
        min: [i32; 2],
        max: [i32; 2],
        normal: [i32; 4],
    }

    const HIDE: u32 = 0;
    const MAXIMIZED: u32 = 3;

    #[link(name = "user32")]
    extern "system" {
        fn GetWindowPlacement(window: isize, placement: *mut Placement) -> i32;
        fn SetWindowPlacement(window: isize, placement: *const Placement) -> i32;
    }

    fn empty() -> Placement {
        Placement { length: std::mem::size_of::<Placement>() as u32, ..Default::default() }
    }

    pub(super) fn read(window: isize) -> Option<([i32; 4], bool)> {
        let mut p = empty();
        let got = unsafe { GetWindowPlacement(window, &mut p) } != 0;
        got.then_some((p.normal, p.show == MAXIMIZED))
    }

    /// Если прежнее место ушло за край (экран отключили), Windows сама вернёт окно на видимое.
    pub(super) fn place(window: isize, normal: [i32; 4]) {
        let mut p = empty();
        if unsafe { GetWindowPlacement(window, &mut p) } == 0 {
            return;
        }
        p.show = HIDE;
        p.normal = normal;
        unsafe {
            SetWindowPlacement(window, &p);
            // второй раз: при переносе на экран с другим масштабом Windows меняет размер после первого
            SetWindowPlacement(window, &p);
        }
    }
}

#[cfg(not(windows))]
mod win {
    pub(super) fn read(_: isize) -> Option<([i32; 4], bool)> {
        None
    }

    pub(super) fn place(_: isize, _: [i32; 4]) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_word_becomes_a_section() {
        assert_eq!(section(Some("apps")), Some("apps".into()));
        assert_eq!(section(None), None);
        assert_eq!(section(Some("")), None);
        assert_eq!(section(Some("apps/../x")), None);
        assert_eq!(section(Some("A")), None);
    }
}
