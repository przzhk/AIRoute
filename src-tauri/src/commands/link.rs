//! Связь глазами окна: попробовать сейчас, разморозить, прочитать журнал.

use crate::link_host::link;
use crate::state::{lock, AppState};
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
pub(crate) async fn release_frozen(app: AppHandle) -> Result<(), String> {
    let link = link(&app).ok_or("AIRoute ещё запускается")?;
    tauri::async_runtime::spawn_blocking(move || link.release()).await.map_err(|e| e.to_string())
}

/// События с запуска программы, новые сверху.
#[tauri::command]
pub(crate) fn get_events(state: State<AppState>) -> Vec<LinkEvent> {
    lock(&state.events).iter().rev().cloned().collect()
}
