//! Закрытие программы и удаление: настройки Windows и программ возвращаются на место.

use crate::diag::{log_line, startup_log};
use crate::relay_host::{bring_up, stop_listener};
use crate::state::{apply_guard, load, AppState, RelayState};
use airoute_core::apply::suspend;
use airoute_core::config::Config;
use airoute_core::platform;
use airoute_core::relay::request_quit;
use std::net::TcpListener;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, RunEvent};

/// Программа закрывается: пора вернуть настройки. При выходе из Windows и выключении компьютера приходит только Exit.
pub(crate) fn closes(event: &RunEvent) -> bool {
    matches!(event, RunEvent::Exit | RunEvent::ExitRequested { code: Some(_), .. })
}

/// Вернуть настройки, остановить релей и sing-box. Повторный вызов ничего не делает: ответ false.
pub(crate) fn shutdown(app: &AppHandle) -> bool {
    let _guard = apply_guard();
    let st = app.state::<AppState>();
    if st.stopped() {
        return false;
    }
    st.set_relay_state(RelayState::Stopped);
    let c = load().unwrap_or_else(|e| {
        log_line(&format!("при закрытии настройки не прочитаны: {e}"));
        Config::default()
    });
    // порядок важен: сначала Windows перестаёт указывать на релей, и только потом он закрывает порт. Запасного
    // DIRECT в PAC нет, и при обратном порядке сайты из списка в этот промежуток показывали бы ошибку прокси
    for m in suspend(&c) {
        log_line(&format!("при закрытии: {m}"));
    }
    stop_listener(app);
    st.singbox.stop_all();
    true
}

/// Последний шаг перед запуском установщика обновления: после него программа сразу завершается.
/// Окна и значок не удаляются, как в штатной очистке Tauri: если установщик не запустится, они понадобятся.
pub(crate) fn stop_for_update(app: &AppHandle) {
    let stopped = shutdown(app);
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
    // прежний слушатель мог ещё не отпустить порт, а сменится порт — сменятся и настройки программ
    let started = Instant::now();
    while port > 0 && TcpListener::bind(("127.0.0.1", port)).is_err() && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(50));
    }
    bring_up(app, port);
}

fn show_tray(app: &AppHandle, visible: bool) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_visible(visible);
    }
}

/// Режим --uninstall: деинсталлятор вызывает его перед удалением файлов. Закрывает работающую копию
/// и возвращает настройки Windows и программ. Окон не показывает: удаление может идти без пользователя.
pub fn release_system() {
    let c = load().unwrap_or_else(|e| {
        startup_log(&format!("при удалении настройки не прочитаны: {e}"));
        Config::default()
    });
    let asked = request_quit(c.relay_port, &c.token);
    let wait = Duration::from_secs(if asked { 10 } else { 0 });
    let closed = platform::wait_own_copies(wait);
    startup_log(&format!("удаление: просьба закрыться принята={asked}, закрылась сама={closed}"));
    // после штатного закрытия возвращать уже нечего, а после аварийного это сделает только этот вызов
    for m in suspend(&c) {
        startup_log(&format!("при удалении: {m}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: при выходе из Windows и выключении компьютера настройки не возвращались. Тогда ExitRequested не приходит:
    /// на WM_ENDSESSION окно отвечает только событием Exit, и процесс сразу завершается.
    #[test]
    fn windows_session_end_restores_the_settings() {
        assert!(closes(&RunEvent::Exit));
        assert!(!closes(&RunEvent::Ready) && !closes(&RunEvent::Resumed) && !closes(&RunEvent::MainEventsCleared));
    }
}
