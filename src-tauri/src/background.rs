//! Фоновые задачи: сторож релея, задержка, статистика, обновления и автопроверка.

use crate::commands::diag::{stats_snapshot, STATS_WANTED};
use crate::diag::log_line;
use crate::pac_guard;
use crate::relay_host::relay_lost;
use crate::state::{load, lock, notify, AppState, RelayState};
use crate::updater::{find_update, Release};
use crate::view::{push_state, push_state_off_worker};
use airoute_core::check::{self, BLOCKED};
use airoute_core::platform;
use airoute_core::relay::{relay_alive, Relay};
use airoute_core::stats::Stats;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) fn start_background(app: &AppHandle) {
    let owner = app.clone();
    std::thread::spawn(move || watchdog(owner));
    tauri::async_runtime::spawn(latency_loop(app.clone()));
    tauri::async_runtime::spawn(stats_loop(app.clone()));
    tauri::async_runtime::spawn(update_loop(app.clone()));
    tauri::async_runtime::spawn(autocheck_loop(app.clone()));
}

/// Сторож релея: два промаха подряд — релей считается упавшим.
fn watchdog(app: AppHandle) {
    let mut misses = 0;
    let mut last_pac = None;
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let st = app.state::<AppState>();
        let RelayState::Ready(port) = st.relay_state() else { continue };
        if !st.listener_running() {
            misses = 0;
            relay_lost(&app, port, "Локальный релей остановился".into());
        } else if relay_alive(port) {
            pac_guard::keep();
            let pac = platform::pac_active(port);
            if last_pac.replace(pac) != Some(pac) {
                push_state(&app);
            }
            misses = 0;
        } else {
            misses += 1;
            if misses >= 2 {
                misses = 0;
                relay_lost(&app, port, format!("релей на порту {port} перестал отвечать"));
            }
        }
    }
}

/// Задержка каждые 5 секунд.
async fn latency_loop(app: AppHandle) {
    loop {
        let relay = lock(&app.state::<AppState>().relay).clone();
        if let Some(relay) = relay.filter(Relay::has_proxies) {
            let point = (chrono::Utc::now().timestamp_millis(), check::latency(&relay).await.ok());
            push_latency(&mut lock(&app.state::<AppState>().latency), point);
            let _ = app.emit("latency", point);
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Кольцо последних измерений задержки: 120 точек — десять минут.
fn push_latency(ring: &mut VecDeque<(i64, Option<u64>)>, point: (i64, Option<u64>)) {
    ring.push_back(point);
    while ring.len() > 120 {
        ring.pop_front();
    }
}

/// Что окну уже отправлено: счётчики того же релея с той же ревизией повторно не шлём.
#[derive(Default)]
struct StatsCursor {
    /// Счётчики (None — релея нет) и их ревизия.
    sent: Option<(Option<Arc<Stats>>, u64)>,
}

impl StatsCursor {
    /// Есть ли что отправить. Если есть, считает это отправленным.
    fn advance(&mut self, stats: Option<&Arc<Stats>>) -> bool {
        let revision = stats.map_or(0, |s| s.revision());
        let unchanged = self.sent.as_ref().is_some_and(|(sent, r)| *r == revision && sent.as_ref().map(Arc::as_ptr) == stats.map(Arc::as_ptr));
        if !unchanged {
            self.sent = Some((stats.cloned(), revision));
        }
        !unchanged
    }
}

/// Статистика каждые 2 секунды, если она изменилась.
async fn stats_loop(app: AppHandle) {
    let mut cursor = StatsCursor::default();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        // страница только что спросила статистику сама и могла ещё не успеть подписаться на события
        if STATS_WANTED.swap(false, Ordering::SeqCst) {
            cursor = StatsCursor::default();
        }
        let stats = lock(&app.state::<AppState>().relay).as_ref().map(|r| r.stats.clone());
        if cursor.advance(stats.as_ref()) {
            let _ = app.emit("stats", &stats_snapshot(stats.as_deref()));
        }
    }
}

/// Обновления: через полминуты после запуска, потом раз в 6 часов.
async fn update_loop(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(30)).await;
    let mut told = String::new();
    loop {
        match find_update(&app).await {
            Ok(found) => {
                if let Some(u) = found.update {
                    let _ = app.emit("update", Release::from(&u));
                    if told != u.version {
                        told = u.version.clone();
                        log_line(&format!("обновление: есть версия {}", u.version));
                        notify(&app, &format!("Вышла AIRoute {}", u.version), "Нажми «Обновить» в окне программы.");
                    }
                }
            }
            Err(e) => log_line(&format!("обновление: {e}")),
        }
        tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
    }
}

/// Автопроверка: связь и страна.
async fn autocheck_loop(app: AppHandle) {
    tokio::time::sleep(Duration::from_secs(8)).await;
    let mut last_ok = None;
    loop {
        let c = load().unwrap_or_default();
        if !c.proxies.is_empty() && c.auto_check_min > 0 {
            autocheck(&app, c.relay_port, &mut last_ok).await;
            push_state_off_worker(&app).await;
        }
        let mins = load().map(|c| c.auto_check_min).unwrap_or(10).max(1) as u64;
        tokio::time::sleep(Duration::from_secs(mins * 60)).await;
    }
}

async fn autocheck(app: &AppHandle, port: u16, last_ok: &mut Option<bool>) {
    let result = check::ip_and_country(port).await;
    let was_ok = last_ok.replace(result.is_ok());
    let notices = match result {
        Ok((ip, country)) => {
            let st = app.state::<AppState>();
            let prev = std::mem::replace(&mut *lock(&st.country), country.clone());
            *lock(&st.ip) = ip;
            autocheck_notices(&prev, was_ok, Ok(&country))
        }
        Err(e) => {
            if was_ok != Some(false) {
                log_line(&format!("автопроверка: {e}"));
            }
            autocheck_notices("", was_ok, Err(&e))
        }
    };
    for (title, body) in notices {
        notify(app, title, &body);
    }
}

/// Какие уведомления показать после автопроверки. Ok — страна IP, Err — почему прокси не ответил.
fn autocheck_notices(prev: &str, was_ok: Option<bool>, result: Result<&str, &str>) -> Vec<(&'static str, String)> {
    let mut out = vec![];
    match result {
        Ok(country) => {
            if was_ok == Some(false) {
                out.push(("Прокси снова работает", format!("Страна IP: {country}")));
            }
            if !prev.is_empty() && !country.is_empty() && prev != country {
                out.push(("Сменилась страна прокси", format!("Было {prev}, стало {country}.")));
            }
            if BLOCKED.contains(&country) && prev != country {
                out.push(("Страна прокси не подходит", format!("{country}: Claude, ChatGPT и Google там не работают.")));
            }
        }
        Err(e) => {
            if was_ok != Some(false) {
                out.push(("Прокси не отвечает", e.to_string()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(n: Vec<(&'static str, String)>) -> Vec<String> {
        n.into_iter().map(|(t, b)| format!("{t}|{b}")).collect()
    }

    #[test]
    fn autocheck_reports_only_changes() {
        assert!(autocheck_notices("", None, Ok("DE")).is_empty());
        assert!(autocheck_notices("DE", Some(true), Ok("DE")).is_empty());
        assert!(autocheck_notices("DE", Some(true), Ok("")).is_empty());
        assert_eq!(titles(autocheck_notices("", Some(false), Ok("DE"))), ["Прокси снова работает|Страна IP: DE"]);
        assert_eq!(titles(autocheck_notices("DE", Some(true), Ok("NL"))), ["Сменилась страна прокси|Было DE, стало NL."]);
        assert_eq!(titles(autocheck_notices("", None, Ok("RU"))), ["Страна прокси не подходит|RU: Claude, ChatGPT и Google там не работают."]);
        assert!(autocheck_notices("RU", Some(true), Ok("RU")).is_empty());
        assert_eq!(autocheck_notices("DE", Some(false), Ok("RU")).len(), 3);
    }

    #[test]
    fn autocheck_reports_failure_once() {
        for was in [None, Some(true)] {
            assert_eq!(titles(autocheck_notices("DE", was, Err("нет связи"))), ["Прокси не отвечает|нет связи"]);
        }
        assert!(autocheck_notices("DE", Some(false), Err("нет связи")).is_empty());
    }

    #[test]
    fn latency_ring_keeps_last_120_points() {
        let mut ring = VecDeque::new();
        for i in 0..125 {
            push_latency(&mut ring, (i, Some(i as u64)));
        }
        assert_eq!((ring.len(), ring.front().unwrap().0, ring.back().unwrap().0), (120, 5, 124));
    }

    #[test]
    fn stats_are_sent_only_when_something_changed() {
        let mut cursor = StatsCursor::default();
        // сначала — даже без релея, потом тишина
        assert!(cursor.advance(None));
        assert!(!cursor.advance(None));
        let stats = Arc::new(Stats::default());
        assert!(cursor.advance(Some(&stats)));
        assert!(!cursor.advance(Some(&stats)));
        let open = stats.open();
        assert!(cursor.advance(Some(&stats)));
        drop(open);
        assert!(cursor.advance(Some(&stats)));
        stats.record("a.com:443", "n", 1, 2, Duration::from_millis(1), None);
        assert!(cursor.advance(Some(&stats)));
        stats.reset();
        assert!(cursor.advance(Some(&stats)));
        // новый релей с той же ревизией тоже надо отправить
        let (a, b) = (Arc::new(Stats::default()), Arc::new(Stats::default()));
        assert!(cursor.advance(Some(&a)));
        assert!(cursor.advance(Some(&b)));
        assert!(cursor.advance(None));
    }
}
