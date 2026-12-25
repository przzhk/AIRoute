//! Настройки: чтение состояния, переключатели, свои адреса, файл настроек, журнал и папка.

use crate::options::{apply_option, split_extra_domains, turn_everything_off};
use crate::pipeline::commit;
use crate::queue::in_settings;
use crate::state::{apply_guard, load};
use crate::view::{active_now, state_view};
use airoute_contract::{Applied, OptionName, RouteOf, State};
use airoute_core::config::{self, Config};
use airoute_core::platform;
use airoute_core::route;
use serde_json::Value;
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt as _;

#[tauri::command]
pub(crate) async fn get_state(app: AppHandle) -> Result<State, String> {
    // При запуске поток применения рассылает WM_SETTINGCHANGE. Поток
    // окна должен обрабатывать сообщения, пока запрос ждёт блокировку.
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = apply_guard();
        Ok(state_view(&app, &load()?))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Переключить одну настройку. Общее для окна и трея; только в потоке настроек.
pub(crate) fn set_option_now(app: &AppHandle, name: &str, value: &Value) -> Result<Applied, String> {
    let option = name.parse::<OptionName>();
    // автозапуск — это запись в реестре: сначала она, потом настройки, одним заданием, чтобы они не разошлись
    if option == Ok(OptionName::Autostart) {
        let al = app.autolaunch();
        let r = if value.as_bool() == Some(true) { al.enable() } else { al.disable() };
        r.map_err(|e| format!("Автозапуск: {e}"))?;
    }
    // неизвестное имя отклоняется внутри commit: при выходе из программы ответ всё равно «завершает работу»
    commit(app, |c| apply_option(c, &option?, value, |c| active_now(app, c)))
}

#[tauri::command]
pub(crate) async fn set_option(app: AppHandle, name: String, value: Value) -> Result<Applied, String> {
    in_settings(app, move |app| set_option_now(app, &name, &value)).await
}

#[tauri::command]
pub(crate) async fn set_extra_domains(app: AppHandle, text: String) -> Result<Applied, String> {
    in_settings(app, move |app| {
        let (list, bad) = split_extra_domains(&text);
        let mut applied = commit(app, |c| {
            c.extra_domains = list;
            Ok(())
        })?;
        if !bad.is_empty() {
            applied.msgs.push(format!("Пропустил, не похоже на адрес: {}", bad.join(", ")));
        }
        Ok(applied)
    })
    .await
}

#[tauri::command]
pub(crate) async fn turn_off(app: AppHandle) -> Result<Applied, String> {
    in_settings(app, |app| {
        commit(app, |c| {
            turn_everything_off(c);
            Ok(())
        })
    })
    .await
}

/// Куда пойдёт адрес: через прокси, отклонён или напрямую.
#[tauri::command]
pub(crate) async fn route_of(address: String) -> Result<RouteOf, String> {
    tauri::async_runtime::spawn_blocking(move || route::route_of(&load()?, &address)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) fn open_log() {
    let p = config::log_path();
    if !p.exists() {
        let _ = std::fs::write(&p, "");
    }
    platform::open_path(&p);
}

#[tauri::command]
pub(crate) fn open_dir() {
    platform::open_path(&config::app_dir());
}

#[tauri::command]
pub(crate) async fn export_settings(app: AppHandle, path: String, with_passwords: bool) -> Result<String, String> {
    // тоже через очередь: в файл попадают все изменения, сделанные раньше
    in_settings(app, move |_| {
        let c = load()?;
        let body = serde_json::to_vec_pretty(&c.export_json(with_passwords)).map_err(|e| e.to_string())?;
        airoute_core::owned::write_atomic(std::path::Path::new(&path), &body)?;
        Ok(if with_passwords {
            "Настройки сохранены вместе с паролями, ключами и ссылками подключения. Храните файл в надёжном месте.".into()
        } else {
            "Настройки сохранены без паролей и ссылок подключения.".into()
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn import_settings(app: AppHandle, path: String) -> Result<Applied, String> {
    in_settings(app, move |app| {
        let b = std::fs::read(&path).map_err(|e| format!("файл не открывается: {e}"))?;
        let inc = Config::parse_import(&b)?;
        let mut incomplete = 0;
        let mut applied = commit(app, |c| {
            let (merged, n) = c.merge_import(inc);
            *c = merged;
            incomplete = n;
            Ok(())
        })?;
        applied.msgs.push("Настройки загружены.".into());
        if incomplete > 0 {
            applied.msgs.push(format!("У {incomplete} прокси нет пароля или ссылки подключения: удалите их и добавьте заново с полными данными."));
        }
        Ok(applied)
    })
    .await
}
