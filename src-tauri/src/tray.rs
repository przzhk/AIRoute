//! Значок в трее и его меню.

use crate::commands::{diag::check_and_notify, proxies::set_active_now, settings::set_option_now};
use crate::diag::log_line;
use crate::lifecycle::quit;
use crate::pipeline::Applied;
use crate::state::{apply_guard, load, lock, next_revision, AppState};
use crate::view::{active_now, proxy_label, push_state};
use crate::window::{hide, show_main_window, toggle_mini_window};
use airoute_core::config::Config;
use airoute_core::link::LinkPhase;
use serde_json::Value;
use std::sync::atomic::Ordering;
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

/// Что показывает трей: строка состояния, галочка, «Разморозить», список прокси и подсказка.
pub(crate) struct TrayModel {
    state: String,
    checked: bool,
    frozen: bool,
    items: Vec<TrayItem>,
    tooltip: String,
}

struct Tray {
    menu: Menu<tauri::Wry>,
    state: MenuItem<tauri::Wry>,
    power: CheckMenuItem<tauri::Wry>,
    /// «Разморозить»: есть в меню, только пока что-то заморожено.
    release: MenuItem<tauri::Wry>,
    release_shown: bool,
    proxies: Submenu<tauri::Wry>,
    /// Что сейчас в подменю; None — перестроить при следующем обновлении.
    items: Option<Vec<TrayItem>>,
    /// Номер показанного состояния.
    revision: u64,
}

static TRAY: Mutex<Option<Tray>> = Mutex::new(None);

/// Слово о состоянии связи — то же, что крупно показывает окно.
fn state_word(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Off => "выключено",
        LinkPhase::Starting => "подключаюсь",
        LinkPhase::Online => "включено",
        LinkPhase::Checking => "проверяю связь",
        LinkPhase::Reconnecting => "переподключаюсь",
        LinkPhase::Offline => "нет сети",
        LinkPhase::Blocked => "страна прокси не подходит",
    }
}

/// «переподключаюсь · Мой»: название прокси — пока им пользуются.
fn state_text(c: &Config, phase: LinkPhase) -> String {
    match c.active_proxy() {
        Some(e) if !matches!(phase, LinkPhase::Off | LinkPhase::Offline) => format!("{} · {}", state_word(phase), proxy_label(e)),
        _ => state_word(phase).into(),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

pub(crate) fn tray_model(c: &Config, active: bool, phase: LinkPhase, frozen: bool) -> TrayModel {
    let items = c
        .proxies
        .iter()
        .map(|e| TrayItem { id: format!("px:{}", e.id), label: proxy_label(e), checked: c.active_proxy().is_some_and(|a| a.id == e.id) })
        .collect();
    let text = state_text(c, phase);
    TrayModel { state: capitalized(&text), checked: active, frozen, items, tooltip: format!("AIRoute: {text}") }
}

/// Текущее состояние для меню, когда окну отдавать нечего.
fn current_model(app: &AppHandle, c: &Config) -> TrayModel {
    let st = app.state::<AppState>();
    let phase = lock(&st.link).phase;
    let frozen = !lock(&st.frozen).is_empty();
    tray_model(c, active_now(app, c), phase, frozen)
}

pub(crate) fn build_tray(app: &AppHandle, c: &Config) -> tauri::Result<()> {
    let state = MenuItem::with_id(app, "state", "AIRoute", false, None::<&str>)?;
    let release = MenuItem::with_id(app, "release", "Разморозить", true, None::<&str>)?;
    let show = MenuItem::with_id(app, "show", "Открыть AIRoute", true, None::<&str>)?;
    let mini = MenuItem::with_id(app, "mini", "Мини-окно", true, None::<&str>)?;
    let power = CheckMenuItem::with_id(app, "power", "Прокси для программ", true, false, None::<&str>)?;
    let proxies = Submenu::with_id(app, "proxies", "Сменить прокси", true)?;
    let check = MenuItem::with_id(app, "check", "Проверить прокси", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let separator = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(app, &[&state, &separator()?, &show, &mini, &separator()?, &power, &proxies, &check, &separator()?, &quit])?;
    *lock(&TRAY) = Some(Tray { menu: menu.clone(), state, power, release, release_shown: false, proxies, items: None, revision: 0 });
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
    display(app, current_model(app, c), 0);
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
        "release" => release_frozen(app),
        "check" => {
            tauri::async_runtime::spawn(check_and_notify(app.clone()));
        }
        "quit" => {
            // в очереди: уже сделанные щелчки успеют примениться
            let owner = app.clone();
            app.state::<AppState>().settings.post(move || {
                quit(&owner);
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

/// «Разморозить»: программы работают, пока связь не восстановится; релей продолжает отклонять.
/// При слиянии с веткой связи здесь должен вызываться тот же код, что у команды release_frozen.
fn release_frozen(app: &AppHandle) {
    app.state::<AppState>().released.store(true, Ordering::SeqCst);
    let owner = app.clone();
    tauri::async_runtime::spawn_blocking(move || push_state(&owner));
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
        post(app, current_model(app, &c), next_revision());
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
    let _ = tray.state.set_text(&model.state);
    let _ = tray.power.set_checked(model.checked);
    if model.frozen != tray.release_shown {
        // сразу под «Прокси для программ»
        let done = if model.frozen { tray.menu.insert(&tray.release, 6) } else { tray.menu.remove(&tray.release) };
        if done.is_ok() {
            tray.release_shown = model.frozen;
        }
    }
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
        let on = tray_model(&c, true, LinkPhase::Online, false);
        assert!(on.checked);
        let items: Vec<_> = on.items.iter().map(|i| (i.id.clone(), i.label.clone(), i.checked)).collect();
        assert_eq!(items, [("px:a".to_string(), "Первый".to_string(), false), ("px:b".to_string(), display.clone(), true)]);
        assert_eq!(on.tooltip, format!("AIRoute: включено · {display}"));
        assert_eq!(on.state, format!("Включено · {display}"));
        let off = tray_model(&c, false, LinkPhase::Off, false);
        assert!(!off.checked && !off.frozen);
        assert_eq!((off.state.as_str(), off.tooltip.as_str()), ("Выключено", "AIRoute: выключено"));
        let empty = tray_model(&Config::default(), false, LinkPhase::Off, false);
        assert!(empty.items.is_empty());
        assert_eq!(empty.tooltip, "AIRoute: выключено");
    }

    #[test]
    fn state_word_follows_the_link() {
        let c = config();
        let display = c.proxies[1].proxy.display();
        for (phase, text) in [
            (LinkPhase::Starting, format!("Подключаюсь · {display}")),
            (LinkPhase::Checking, format!("Проверяю связь · {display}")),
            (LinkPhase::Reconnecting, format!("Переподключаюсь · {display}")),
            (LinkPhase::Offline, "Нет сети".to_string()),
            (LinkPhase::Blocked, format!("Страна прокси не подходит · {display}")),
        ] {
            let model = tray_model(&c, true, phase, true);
            assert_eq!(model.state, text, "{phase:?}");
            assert!(model.frozen && model.checked, "{phase:?}");
        }
    }
}
