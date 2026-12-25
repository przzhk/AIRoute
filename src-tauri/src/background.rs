//! Фоновые задачи: сторож релея, статистика, обновления и автопроверка. Связь с прокси ведёт airoute_core::link.

use crate::commands::diag::{stats_snapshot, STATS_WANTED};
use crate::diag::log_line;
use crate::link_host::link;
use crate::pac_guard;
use crate::relay_host::relay_lost;
use crate::state::{load, lock, notify, AppState, RelayState};
use crate::updater::{find_update, release_of};
use crate::view::push_state;
use airoute_core::platform;
use airoute_core::relay::relay_alive;
use airoute_core::stats::Counters;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub(crate) fn start_background(app: &AppHandle) {
    let owner = app.clone();
    std::thread::spawn(move || watchdog(owner));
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

/// Что окну уже отправлено: счётчики того же релея с той же ревизией повторно не шлём.
#[derive(Default)]
struct StatsCursor {
    /// Счётчики (None — релея нет) и их ревизия.
    sent: Option<(Option<Arc<Counters>>, u64)>,
}

impl StatsCursor {
    /// Есть ли что отправить. Если есть, считает это отправленным.
    fn advance(&mut self, stats: Option<&Arc<Counters>>) -> bool {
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
                if let Some(u) = found {
                    let _ = app.emit("update", release_of(&u));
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

/// Автопроверка по своему расписанию: связь и страна, все службы разом. Когда AIRoute выключен, ничего не спрашивает.
/// Уведомления о переменах шлёт сама связь.
async fn autocheck_loop(app: AppHandle) {
    loop {
        let mins = load().map(|c| c.auto_check_min).unwrap_or(10);
        tokio::time::sleep(Duration::from_secs(u64::from(mins.max(1)) * 60)).await;
        if mins > 0 {
            if let Some(link) = link(&app) {
                link.recheck();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_are_sent_only_when_something_changed() {
        let mut cursor = StatsCursor::default();
        // сначала — даже без релея, потом тишина
        assert!(cursor.advance(None));
        assert!(!cursor.advance(None));
        let stats = Arc::new(Counters::default());
        assert!(cursor.advance(Some(&stats)));
        assert!(!cursor.advance(Some(&stats)));
        let open = stats.open("a.com:443");
        assert!(cursor.advance(Some(&stats)));
        drop(open);
        assert!(cursor.advance(Some(&stats)));
        stats.record("a.com:443", "n", 1, 2, Duration::from_millis(1), None);
        assert!(cursor.advance(Some(&stats)));
        stats.reset();
        assert!(cursor.advance(Some(&stats)));
        // новый релей с той же ревизией тоже надо отправить
        let (a, b) = (Arc::new(Counters::default()), Arc::new(Counters::default()));
        assert!(cursor.advance(Some(&a)));
        assert!(cursor.advance(Some(&b)));
        assert!(cursor.advance(None));
    }
}
