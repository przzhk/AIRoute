//! Конец сеанса Windows для процесса без окон: о выходе и выключении узнают только окна.

use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG, WINDOW_EX_STYLE, WM_ENDSESSION, WNDCLASSW, WS_OVERLAPPED,
};

static ON_END: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Вызывает `f`, когда пользователь выходит из Windows или выключает компьютер. Действует один вызов на процесс.
pub fn on_session_end(f: impl Fn() + Send + Sync + 'static) {
    if ON_END.set(Box::new(f)).is_err() {
        return;
    }
    std::thread::spawn(|| {
        let class = WNDCLASSW { lpfnWndProc: Some(window_proc), lpszClassName: w!("AIRouteSessionEnd"), ..Default::default() };
        // SAFETY: класс и окно живут до конца процесса, окно обслуживает этот же поток. Окно обычное, но не показывается:
        // окнам только для сообщений Windows о конце сеанса не сообщает
        unsafe {
            RegisterClassW(&class);
            if CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WS_OVERLAPPED, 0, 0, 0, 0, None, None, None, None).is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                DispatchMessageW(&msg);
            }
        }
    });
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // wparam = 0: выход отменили
    if msg == WM_ENDSESSION && wparam.0 != 0 {
        if let Some(f) = ON_END.get() {
            f();
        }
        return LRESULT(0);
    }
    DefWindowProcW(window, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, SendMessageW};

    fn own_window() -> Option<HWND> {
        let mut last = None;
        // SAFETY: только поиск окон
        unsafe {
            while let Ok(found) = FindWindowExW(None, last, w!("AIRouteSessionEnd"), None) {
                let mut pid = 0;
                GetWindowThreadProcessId(found, Some(&mut pid));
                if pid == std::process::id() {
                    return Some(found);
                }
                last = Some(found);
            }
        }
        None
    }

    #[test]
    fn only_a_real_session_end_is_reported() {
        let (tx, ended) = mpsc::channel();
        on_session_end(move || tx.send(()).unwrap());
        let window = (0..100).find_map(|_| {
            std::thread::sleep(Duration::from_millis(20));
            own_window()
        });
        let window = window.expect("окно создано");
        // SAFETY: окно этого же процесса
        unsafe {
            SendMessageW(window, WM_ENDSESSION, Some(WPARAM(0)), None);
            assert!(ended.try_recv().is_err(), "выход отменили");
            SendMessageW(window, WM_ENDSESSION, Some(WPARAM(1)), None);
        }
        ended.try_recv().expect("сеанс закончился");
    }
}
