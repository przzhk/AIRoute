//! Закрытие программы и удаление: настройки Windows и программ возвращаются на место.

use crate::diag::{log_line, startup_log, startup_log_path};
use crate::link_host::link;
use crate::pac_guard;
use crate::relay_host::{bring_up, stop_listener};
use crate::state::{apply_guard, load, AppState, RelayState};
use airoute_core::apply::suspend;
use airoute_core::config::Config;
use airoute_core::platform;
use airoute_core::relay::{guard_serves, request_quit};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_autostart::ManagerExt as _;

/// Программа закрывается: пора вернуть настройки. При выходе из Windows и выключении компьютера приходит только Exit.
pub(crate) fn closes(event: &RunEvent) -> bool {
    matches!(event, RunEvent::Exit | RunEvent::ExitRequested { code: Some(_), .. })
}

/// Зачем останавливается программа.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stop {
    Exit,
    Update,
}

/// Возвращает ли эта остановка настройки Windows и программ. Обновление с защитой их оставляет: пока идёт установка,
/// порт вместо программы держит сторож, и никто не идёт напрямую.
fn returns_settings(why: Stop, c: &Config) -> bool {
    why == Stop::Exit || !(c.protect && c.system_pac)
}

/// Пока настройки применены, а автозапуска нет, после перезагрузки без штатного выхода (сбой питания, синий экран)
/// вернуть их некому: Windows один раз запустит AIRoute сама.
pub(crate) fn keep_run_once(app: &AppHandle, c: &Config, applied: bool) {
    let autostart = app.autolaunch().is_enabled().unwrap_or(c.autostart);
    if let Err(e) = platform::keep_run_once(applied && !autostart) {
        log_line(&format!("запуск после перезагрузки: {e}"));
    }
}

/// Вернуть настройки, остановить релей и sing-box. Повторный вызов ничего не делает: ответ false.
pub(crate) fn shutdown(app: &AppHandle) -> bool {
    stop(app, Stop::Exit)
}

fn stop(app: &AppHandle, why: Stop) -> bool {
    let _guard = apply_guard();
    let st = app.state::<AppState>();
    if st.stopped() {
        return false;
    }
    st.set_relay_state(RelayState::Stopped);
    // первым делом отпустить замороженное: дальше остальное может занять секунды. Сначала связь — иначе она заморозит снова
    if let Some(link) = link(app) {
        link.stop();
    }
    pac_guard::thaw();
    let c = load().unwrap_or_else(|e| {
        log_line(&format!("при закрытии настройки не прочитаны: {e}"));
        // защита была включена — обновление не должно ничего снимать
        let protect = st.protect.load(Ordering::SeqCst);
        Config { protect, system_pac: protect, ..Config::default() }
    });
    if returns_settings(why, &c) {
        // порядок важен: сначала Windows перестаёт указывать на релей, и только потом он закрывает порт. Запасного
        // DIRECT в PAC нет, и при обратном порядке сайты из списка в этот промежуток показывали бы ошибку прокси
        let left = suspend(&c);
        for m in &left {
            log_line(&format!("при закрытии: {m}"));
        }
        // не вернулось — после перезагрузки AIRoute попробует снова
        keep_run_once(app, &c, !left.is_empty());
    } else {
        // порт займёт сторож: он должен работать, даже если релей так и не поднялся
        pac_guard::keep(c.relay_port);
    }
    stop_listener(app);
    pac_guard::dismiss();
    st.singbox.stop_all();
    true
}

/// Закрывает программу совсем: из меню трея и по просьбе /quit. Вызывать не из главного потока.
pub(crate) fn quit(app: &AppHandle) {
    shutdown(app);
    leave(app);
}

/// Завершает главный цикл, даже если открыто меню трея. Одного exit мало: пока меню открыто, цикл событий принимает
/// просьбу о выходе, но не доходит до состояния, в котором её выполняет, а после закрытия меню ждёт следующего события.
/// Поэтому закрываем меню сами и посылаем пустые события, пока цикл не закончится.
fn leave(app: &AppHandle) {
    app.exit(0);
    while app.run_on_main_thread(close_menu).is_ok() {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Закрывает меню, открытое этим потоком; если меню нет, ничего не делает.
fn close_menu() {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn EndMenu() -> i32;
        }
        // SAFETY: у вызова нет условий, без меню он только возвращает ошибку
        unsafe { EndMenu() };
    }
}

/// Последний шаг перед запуском установщика обновления: после него программа сразу завершается.
/// Окна и значок не удаляются, как в штатной очистке Tauri: если установщик не запустится, они понадобятся.
pub(crate) fn stop_for_update(app: &AppHandle) {
    let stopped = stop(app, Stop::Update);
    app.state::<AppState>().stopped_for_update.store(stopped, Ordering::SeqCst);
    // иначе у завершённой программы значок остался бы в трее, пока на него не наведут мышь
    show_tray(app, false);
}

/// Установщик не запустился: программа работает дальше, как до попытки обновиться.
pub(crate) fn resume_after_update(app: &AppHandle) {
    if !app.state::<AppState>().resume_after_update() {
        return;
    }
    log_line("обновление не установилось, программа продолжает работу");
    show_tray(app, true);
    let port = load().map(|c| c.relay_port).unwrap_or_default();
    // прежний слушатель мог ещё не отпустить порт, а сменится порт — сменятся и настройки программ. Сторожа,
    // занявшего порт, попросит сам запуск релея
    if !guard_serves(port) {
        pac_guard::wait_port(port);
    }
    if let Some(link) = link(app) {
        link.start_again();
    }
    bring_up(app, port);
}

fn show_tray(app: &AppHandle, visible: bool) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_visible(visible);
    }
}

/// Что показать деинсталлятору, когда вернулось не всё. NSIS читает UTF-16LE.
fn report(left: &[String], log: &str) -> Vec<u8> {
    let text = format!("AIRoute не смог вернуть часть настроек, проверьте их вручную.\r\n\r\n{}\r\n\r\nЖурнал: {log}\r\n", left.join("\r\n"));
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Режим --uninstall: деинсталлятор вызывает его перед удалением файлов. Закрывает работающую копию
/// и возвращает настройки Windows и программ. Окон не показывает: удаление может идти без пользователя.
/// Ответ — код выхода: не 0, если что-то вернуть не удалось; список тогда пишется в `report_to`.
pub fn release_system(report_to: Option<PathBuf>) -> i32 {
    let c = load().unwrap_or_else(|e| {
        startup_log(&format!("при удалении настройки не прочитаны: {e}"));
        Config::default()
    });
    let asked = request_quit(c.relay_port, &c.token);
    let wait = Duration::from_secs(if asked { 10 } else { 0 });
    let closed = platform::wait_own_copies(wait);
    startup_log(&format!("удаление: просьба закрыться принята={asked}, закрылась сама={closed}"));
    // после штатного закрытия возвращать уже нечего, а после аварийного это сделает только этот вызов
    let left = suspend(&c);
    for m in &left {
        startup_log(&format!("при удалении: {m}"));
    }
    // программы скоро не станет, запускать после перезагрузки будет нечего
    if let Err(e) = platform::keep_run_once(false) {
        startup_log(&format!("при удалении: запуск после перезагрузки: {e}"));
    }
    // PAC больше не наш: сторож уходит сам в течение секунды
    pac_guard::wait_gone(Duration::from_secs(5));
    if left.is_empty() {
        return 0;
    }
    if let Some(path) = report_to {
        if let Err(e) = std::fs::write(path, report(&left, &startup_log_path())) {
            startup_log(&format!("при удалении: список не записан: {e}"));
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_under_protection_leaves_the_settings_in_place() {
        let on = Config { protect: true, system_pac: true, ..Config::default() };
        assert!(!returns_settings(Stop::Update, &on));
        assert!(returns_settings(Stop::Exit, &on), "выход по просьбе человека возвращает всё");
        for off in [Config { protect: false, ..on.clone() }, Config { system_pac: false, ..on.clone() }] {
            assert!(returns_settings(Stop::Update, &off));
        }
    }

    #[test]
    fn the_uninstaller_is_told_what_was_not_returned() {
        let bytes = report(&["Claude Code: нет доступа".into(), "Codex CLI: занят".into()], "журнал.log");
        let text = String::from_utf16(&bytes.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()).unwrap();
        assert!(text.contains("\r\nClaude Code: нет доступа\r\nCodex CLI: занят\r\n") && text.contains("журнал.log"), "{text}");
    }

    /// Было: при выходе из Windows и выключении компьютера настройки не возвращались. Тогда ExitRequested не приходит:
    /// на WM_ENDSESSION окно отвечает только событием Exit, и процесс сразу завершается.
    #[test]
    fn windows_session_end_restores_the_settings() {
        assert!(closes(&RunEvent::Exit));
        assert!(!closes(&RunEvent::Ready) && !closes(&RunEvent::Resumed) && !closes(&RunEvent::MainEventsCleared));
    }

    /// Было: POST /quit при открытом меню трея возвращал настройки, но процесс оставался. Меню открывается так же, как у
    /// значка в трее, но на отдельном невидимом рабочем столе: на экране ничего не появляется.
    #[cfg(windows)]
    #[test]
    fn program_ends_while_the_tray_menu_is_open() {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;
        use windows::core::w;
        use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
        use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS};
        use windows::Win32::UI::WindowsAndMessaging::*;

        static MENU_OPEN: AtomicBool = AtomicBool::new(false);
        unsafe extern "system" fn owner(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            match msg {
                WM_APP => {
                    let menu = CreatePopupMenu().unwrap();
                    AppendMenuW(menu, MF_STRING, 1, w!("x")).unwrap();
                    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN, 0, 0, None, window, None);
                }
                WM_ENTERIDLE => MENU_OPEN.store(true, Ordering::SeqCst),
                _ => {}
            }
            DefWindowProcW(window, msg, wparam, lparam)
        }

        let (tx, ended) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: стол, класс и окно живут до конца процесса и принадлежат этому потоку
            let window = unsafe {
                let desktop = CreateDesktopW(w!("airoute-test-menu"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x1000_0000, None).unwrap();
                SetThreadDesktop(desktop).unwrap();
                let class = WNDCLASSW { lpfnWndProc: Some(owner), lpszClassName: w!("airoute-test-menu"), ..Default::default() };
                RegisterClassW(&class);
                CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WS_OVERLAPPED, 0, 0, 0, 0, None, None, None, None).unwrap()
            };
            let app = tauri::Builder::default().any_thread().build(tauri::generate_context!()).unwrap();
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                while !MENU_OPEN.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                leave(&handle);
            });
            // SAFETY: своё окно
            unsafe { PostMessageW(Some(window), WM_APP, WPARAM(0), LPARAM(0)).unwrap() };
            let code = app.run_return(|_, _| {});
            tx.send(code).unwrap();
        });
        let ended = ended.recv_timeout(Duration::from_secs(10));
        assert!(MENU_OPEN.load(Ordering::SeqCst), "меню не открылось");
        assert_eq!(ended, Ok(0), "главный цикл не закончился");
    }
}
