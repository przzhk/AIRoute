//! Закрытие программы и удаление: настройки Windows и программ возвращаются на место.

use crate::diag::{log_line, startup_log};
use crate::relay_host::stop_listener;
use crate::state::{apply_guard, load, AppState, RelayState};
use airoute_core::apply::suspend;
use airoute_core::config::Config;
use airoute_core::platform;
use airoute_core::relay::request_quit;
use std::time::Duration;
use tauri::{AppHandle, Manager, RunEvent};

/// Программа закрывается: пора вернуть настройки. При выходе из Windows и выключении компьютера приходит только Exit.
pub(crate) fn closes(event: &RunEvent) -> bool {
    matches!(event, RunEvent::Exit | RunEvent::ExitRequested { code: Some(_), .. })
}

/// Остановить релей, вернуть настройки и остановить sing-box. Повторный вызов ничего не делает.
pub(crate) fn shutdown(app: &AppHandle) {
    let _guard = apply_guard();
    let st = app.state::<AppState>();
    if st.stopped() {
        return;
    }
    st.set_relay_state(RelayState::Stopped);
    stop_listener(app);
    let c = load().unwrap_or_else(|e| {
        log_line(&format!("при закрытии настройки не прочитаны: {e}"));
        Config::default()
    });
    for m in suspend(&c) {
        log_line(&format!("при закрытии: {m}"));
    }
    st.singbox.stop_all();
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
