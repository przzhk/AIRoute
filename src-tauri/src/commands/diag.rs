//! Проверки прокси, статистика, задержка и сообщения интерфейса о себе.

use crate::diag::startup_log;
use crate::state::{load, lock, notify, AppState};
use crate::view::push_state_off_worker;
use crate::window::{create_mini_in_background, pause_if_hidden};
use airoute_core::check::{self, CheckItem};
use airoute_core::stats::{Snapshot, Stats};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, State};

/// Главный интерфейс загрузился.
pub(crate) static UI_READY: AtomicBool = AtomicBool::new(false);
/// Страница спрашивала статистику: следующую рассылку сделать, даже если счётчики не менялись.
pub(crate) static STATS_WANTED: AtomicBool = AtomicBool::new(false);

/// Проверить прокси, запомнить страну и IP и обновить окно.
async fn check_proxy(app: &AppHandle) -> Result<Vec<CheckItem>, String> {
    let c = load()?;
    let items = check::run_checks(&c).await;
    let (country, ip) = country_and_ip(&items);
    let st = app.state::<AppState>();
    if let Some(country) = country {
        *lock(&st.country) = country;
    }
    if let Some(ip) = ip {
        *lock(&st.ip) = ip;
    }
    push_state_off_worker(app).await;
    Ok(items)
}

/// Страна и внешний IP из результатов проверки; None — проверка их не узнала, прежние остаются.
fn country_and_ip(items: &[CheckItem]) -> (Option<String>, Option<String>) {
    let (mut country, mut ip) = (None, None);
    for it in items {
        if it.id == "country" && it.status != "warn" {
            country = Some(it.text.split_whitespace().next().unwrap_or("").to_string());
        }
        if it.id == "conn" && it.status == "ok" {
            ip = Some(it.text.trim_start_matches("Внешний IP: ").to_string());
        }
    }
    (country, ip)
}

/// Проверка из меню трея: итог приходит уведомлением.
pub(crate) async fn check_and_notify(app: AppHandle) {
    let items = check_proxy(&app).await.unwrap_or_default();
    let (title, body) = check_summary(&items);
    notify(&app, title, &body);
    let _ = app.emit("checks", items);
}

fn check_summary(items: &[CheckItem]) -> (&'static str, String) {
    let bad: Vec<String> = items.iter().filter(|i| i.status == "fail").map(|i| format!("{}: {}", i.name, i.text)).collect();
    if bad.is_empty() {
        ("Прокси работает", items.iter().map(|i| i.text.clone()).take(2).collect::<Vec<_>>().join(" · "))
    } else {
        ("С прокси что-то не так", bad.join("\n"))
    }
}

#[tauri::command]
pub(crate) async fn run_checks(app: AppHandle) -> Result<Vec<CheckItem>, String> {
    check_proxy(&app).await
}

#[tauri::command]
pub(crate) async fn run_speed() -> Result<f64, String> {
    check::speed(load()?.relay_port).await
}

/// Снимок счётчиков; без релея — пустой.
pub(crate) fn stats_snapshot(stats: Option<&Stats>) -> Snapshot {
    stats.map_or_else(|| Stats::default().snapshot(), Stats::snapshot)
}

#[tauri::command]
pub(crate) fn get_stats(state: State<AppState>) -> Snapshot {
    STATS_WANTED.store(true, Ordering::SeqCst);
    stats_snapshot(lock(&state.relay).as_ref().map(|r| &*r.stats))
}

#[tauri::command]
pub(crate) fn reset_stats(state: State<AppState>) {
    if let Some(r) = lock(&state.relay).as_ref() {
        r.stats.reset();
    }
}

#[tauri::command]
pub(crate) fn get_latency(state: State<AppState>) -> Vec<(i64, Option<u64>)> {
    lock(&state.latency).iter().cloned().collect()
}

#[tauri::command]
pub(crate) fn ui_ready(window: tauri::WebviewWindow) {
    startup_log(&format!("интерфейс загрузился ({})", window.label()));
    pause_if_hidden(&window);
    if window.label() == "main" {
        UI_READY.store(true, Ordering::SeqCst);
        create_mini_in_background(window.app_handle().clone());
    }
}

#[tauri::command]
pub(crate) fn ui_error(window: tauri::WebviewWindow, msg: String) {
    startup_log(&format!("ошибка интерфейса ({}): {msg}", window.label()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, status: &str, text: &str) -> CheckItem {
        CheckItem { id: id.into(), name: id.into(), status: status.into(), text: text.into(), ms: None }
    }

    #[test]
    fn country_and_ip_come_from_check_lines() {
        let ok = [item("conn", "ok", "Внешний IP: 1.2.3.4"), item("country", "ok", "DE")];
        assert_eq!(country_and_ip(&ok), (Some("DE".into()), Some("1.2.3.4".into())));
        // неподходящая страна тоже запоминается
        let blocked = [item("country", "fail", "RU — Claude, ChatGPT и Google там не работают.")];
        assert_eq!(country_and_ip(&blocked), (Some("RU".into()), None));
        let unknown = [item("conn", "fail", "Прокси не ответил вовремя"), item("country", "warn", "Не удалось узнать страну")];
        assert_eq!(country_and_ip(&unknown), (None, None));
    }

    fn check(name: &str, status: &str, text: &str) -> CheckItem {
        CheckItem { id: "x".into(), name: name.into(), status: status.into(), text: text.into(), ms: None }
    }

    #[test]
    fn check_from_tray_reports_first_two_lines_or_all_failures() {
        let ok = [check("Связь", "ok", "Внешний IP: 1.1.1.1"), check("Страна IP", "warn", "Не удалось узнать страну"), check("claude.ai", "ok", "отвечает")];
        assert_eq!(check_summary(&ok), ("Прокси работает", "Внешний IP: 1.1.1.1 · Не удалось узнать страну".to_string()));
        let bad = [check("Связь", "ok", "да"), check("Страна IP", "fail", "RU"), check("claude.ai", "fail", "нет")];
        assert_eq!(check_summary(&bad), ("С прокси что-то не так", "Страна IP: RU\nclaude.ai: нет".to_string()));
        assert_eq!(check_summary(&[]), ("Прокси работает", String::new()));
    }

    #[test]
    fn stats_without_relay_are_empty() {
        let v = serde_json::to_value(stats_snapshot(None)).unwrap();
        assert_eq!(v, serde_json::json!({"active": 0, "total_up": 0, "total_down": 0, "hosts": [], "log": []}));
    }
}
