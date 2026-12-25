//! Связь глазами окна: попробовать сейчас, разморозить, прочитать журнал.

use crate::link_host::link;
use crate::state::{apply_guard, load, lock, AppState};
use crate::view::publish_state;
use airoute_contract::Applied;
use airoute_core::link::LinkEvent;
use tauri::{AppHandle, State};

/// Не ждать назначенной попытки.
#[tauri::command]
pub(crate) fn retry_link(app: AppHandle) {
    if let Some(link) = link(&app) {
        link.retry();
    }
}

/// «Разморозить»: программы работают, пока связь не восстановится хотя бы раз. Релей по-прежнему отказывает.
#[tauri::command]
pub(crate) async fn release_frozen(app: AppHandle) -> Result<Applied, String> {
    tauri::async_runtime::spawn_blocking(move || {
        release_now(&app)?;
        let _guard = apply_guard();
        let c = load()?;
        Ok(Applied { state: publish_state(&app, &c), msgs: vec![], errors: vec![] })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// То же делает пункт «Разморозить» в трее. Не для главного потока: разморозка может ждать сторожа.
pub(crate) fn release_now(app: &AppHandle) -> Result<(), String> {
    link(app).ok_or("AIRoute ещё запускается")?.release();
    Ok(())
}

/// События с запуска программы, новые сверху.
#[tauri::command]
pub(crate) fn get_events(state: State<AppState>) -> Vec<LinkEvent> {
    lock(&state.events).iter().rev().cloned().collect()
}
