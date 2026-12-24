//! Программы на компьютере: перезапуск, запуск, значки, какие установлены.

use crate::view::push_state_off_worker;
use airoute_core::config;
use airoute_core::platform::{self, APPS};
use std::collections::HashMap;
use std::time::Duration;
use tauri::AppHandle;

#[tauri::command]
pub(crate) async fn restart_app(app: AppHandle, id: String) -> Result<String, String> {
    let r = tauri::async_runtime::spawn_blocking(move || platform::restart_app(&id)).await.map_err(|e| e.to_string())?;
    push_state_off_worker(&app).await;
    r
}

/// «Закрыть программы и выключить»: закрывает все и отвечает, что не закрылось.
#[tauri::command]
pub(crate) async fn close_apps(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    let close = move || ids.iter().filter_map(|id| platform::close_app(id).err()).collect::<Vec<_>>();
    let failed = tauri::async_runtime::spawn_blocking(close).await.map_err(|e| e.to_string())?;
    push_state_off_worker(&app).await;
    if failed.is_empty() { Ok(()) } else { Err(failed.join(" ")) }
}

#[tauri::command]
pub(crate) async fn launch_app(app: AppHandle, id: String) -> Result<String, String> {
    let r = tauri::async_runtime::spawn_blocking(move || platform::launch_app(&id)).await.map_err(|e| e.to_string())?;
    // программа появляется в списке процессов не сразу
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        push_state_off_worker(&app).await;
    });
    r
}

/// Настоящие значки программ: из их exe или из пакета Microsoft Store. Кэшируются в папке icons.
#[tauri::command]
pub(crate) async fn get_app_icons(refresh: bool) -> HashMap<String, String> {
    tauri::async_runtime::spawn_blocking(move || load_app_icons(refresh)).await.unwrap_or_default()
}

fn load_app_icons(refresh: bool) -> HashMap<String, String> {
    use base64::Engine;
    let dir = config::app_dir().join("icons-v3"); // v3: прозрачный значок ChatGPT больше не берём
    let _ = std::fs::create_dir_all(&dir);
    let mut out = HashMap::new();
    for a in APPS {
        let f = dir.join(format!("{}.png", a.id));
        let png = if !refresh && f.is_file() {
            std::fs::read(&f).ok()
        } else {
            let p = platform::app_icon_png(a.id);
            if let Some(b) = &p {
                let _ = std::fs::write(&f, b);
            }
            p
        };
        if let Some(b) = png {
            out.insert(a.id.to_string(), format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
        }
    }
    out
}

/// Какие из известных программ установлены на компьютере.
#[tauri::command]
pub(crate) async fn get_installed_apps() -> HashMap<String, bool> {
    tauri::async_runtime::spawn_blocking(platform::installed_apps).await.unwrap_or_default()
}
