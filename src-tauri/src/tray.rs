//! Значок в трее и его меню.

use crate::commands::{diag::check_and_notify, proxies::set_active_now, settings::set_option_now};
use crate::diag::log_line;
use crate::lifecycle::shutdown;
use crate::pipeline::Applied;
use crate::state::{apply_guard, load, lock, next_revision, AppState};
use crate::view::{active_now, proxy_label};
use crate::window::{hide, show_main_window, toggle_mini_window};
use airoute_core::config::Config;
use serde_json::Value;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

/// Пункт подменю «Сменить прокси».
#[derive(Debug, PartialEq)]
pub(crate) struct TrayItem {
    id: String,
    label: String,
    checked: bool,
}

/// Что показывает трей: галочка, список прокси и подсказка.
pub(crate) struct TrayModel {
    checked: bool,
    items: Vec<TrayItem>,
    tooltip: String,
}

struct Tray {
    power: CheckMenuItem<tauri::Wry>,
    proxies: Submenu<tauri::Wry>,
    /// Что сейчас в подменю; None — перестроить при следующем обновлении.
    items: Option<Vec<TrayItem>>,
    /// Номер показанного состояния.
    revision: u64,
}

static TRAY: Mutex<Option<Tray>> = Mutex::new(None);

pub(crate) fn tray_model(c: &Config, active: bool) -> TrayModel {
    let items = c
        .proxies
        .iter()
        .map(|e| TrayItem { id: format!("px:{}", e.id), label: proxy_label(e), checked: c.active_proxy().is_some_and(|a| a.id == e.id) })
        .collect();
    let tooltip = match (active, c.active_proxy()) {
        (true, Some(e)) => format!("AIRoute: включено · {}", proxy_label(e)),
        _ => "AIRoute: выключено".into(),
    };
    TrayModel { checked: active, items, tooltip }
}

pub(crate) fn build_tray(app: &AppHandle, c: &Config) -> tauri::Result<()> {
    let active = active_now(app, c);
    let show = MenuItem::with_id(app, "show", "Открыть AIRoute", true, None::<&str>)?;
    let mini = MenuItem::with_id(app, "mini", "Мини-окно", true, None::<&str>)?;
    let power = CheckMenuItem::with_id(app, "power", "Прокси для программ", true, active, None::<&str>)?;
    let proxies = Submenu::with_id(app, "proxies", "Сменить прокси", true)?;
    let check = MenuItem::with_id(app, "check", "Проверить прокси", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &mini, &PredefinedMenuItem::separator(app)?, &power, &proxies, &check, &PredefinedMenuItem::separator(app)?, &quit])?;
    *lock(&TRAY) = Some(Tray { power, proxies, items: None, revision: 0 });
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("AIRoute")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| on_menu(app, ev.id().as_ref()))
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                let app = tray.app_handle();
                match app.get_webview_window("main") {
                    Some(w) if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) => hide(&w),
                    _ => show_main_window(app),
                }
            }
        })
        .build(app)?;
    // 0 — меньше любого номера состояния: всё, что придёт из фона, новее
    display(app, tray_model(c, active), 0);
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    // Windows сама переключает галочку у нажатого пункта, поэтому подменю после щелчка строим заново
    if let Some(tray) = lock(&TRAY).as_mut() {
        tray.items = None;
    }
    match id {
        "show" => show_main_window(app),
        "mini" => toggle_mini_window(app),
        "power" => change_settings(app, |app| set_option_now(app, "togglePower", &Value::Null)),
        "check" => {
            tauri::async_runtime::spawn(check_and_notify(app.clone()));
        }
        "quit" => {
            // в очереди: уже сделанные щелчки успеют примениться
            let owner = app.clone();
            app.state::<AppState>().settings.post(move || {
                shutdown(&owner);
                owner.exit(0);
            });
        }
        _ => {
            if let Some(proxy) = id.strip_prefix("px:") {
                let proxy = proxy.to_string();
                change_settings(app, move |app| set_active_now(app, proxy));
            }
        }
    }
}

/// Изменение настроек из меню. Если не получилось, возвращаем меню в настоящее состояние.
fn change_settings(app: &AppHandle, change: impl FnOnce(&AppHandle) -> Result<Applied, String> + Send + 'static) {
    let owner = app.clone();
    app.state::<AppState>().settings.post(move || {
        if let Err(e) = change(&owner) {
            log_line(&format!("трей: {e}"));
            refresh(&owner);
        }
    });
}

fn refresh(app: &AppHandle) {
    let _guard = apply_guard();
    if let Ok(c) = load() {
        post(app, tray_model(&c, active_now(app, &c)), next_revision());
    }
}

/// Меню трея меняем только в главном потоке, чтобы не было взаимной блокировки.
pub(crate) fn post(app: &AppHandle, model: TrayModel, revision: u64) {
    let owner = app.clone();
    let _ = app.run_on_main_thread(move || display(&owner, model, revision));
}

/// Только в главном потоке.
fn display(app: &AppHandle, model: TrayModel, revision: u64) {
    let mut tray = lock(&TRAY);
    let Some(tray) = tray.as_mut() else { return };
    if revision < tray.revision {
        return;
    }
    tray.revision = revision;
    let _ = tray.power.set_checked(model.checked);
    if tray.items.as_ref() != Some(&model.items) {
        while let Ok(Some(_)) = tray.proxies.remove_at(0) {}
        for item in &model.items {
            if let Ok(it) = CheckMenuItem::with_id(app, &item.id, &item.label, true, item.checked, None::<&str>) {
                let _ = tray.proxies.append(&it);
            }
        }
        tray.items = Some(model.items);
    }
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(model.tooltip));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_core::config::ProxyEntry;
    use airoute_core::proxy::Proxy;

    fn config() -> Config {
        let entry = |id: &str, name: &str| {
            let proxy = Proxy { scheme: "socks5".into(), host: "10.0.0.1".into(), port: 1080, user: String::new(), pass: String::new() };
            ProxyEntry { id: id.into(), name: name.into(), proxy }
        };
        Config { proxies: vec![entry("a", "Первый"), entry("b", "")], active: "b".into(), ..Config::default() }
    }

    #[test]
    fn tray_lists_proxies_and_marks_the_active_one() {
        let c = config();
        let display = c.proxies[1].proxy.display();
        let on = tray_model(&c, true);
        assert!(on.checked);
        let items: Vec<_> = on.items.iter().map(|i| (i.id.clone(), i.label.clone(), i.checked)).collect();
        assert_eq!(items, [("px:a".to_string(), "Первый".to_string(), false), ("px:b".to_string(), display.clone(), true)]);
        assert_eq!(on.tooltip, format!("AIRoute: включено · {display}"));
        let off = tray_model(&c, false);
        assert!(!off.checked);
        assert_eq!(off.tooltip, "AIRoute: выключено");
        let empty = tray_model(&Config::default(), true);
        assert!(empty.items.is_empty());
        assert_eq!(empty.tooltip, "AIRoute: выключено");
    }
}
