//! Чем связь (airoute_core::link) пользуется в программе: настройки, окно, уведомления, sing-box, извещения Windows.
//! Методы `Host` вызываются изнутри связи, поэтому не ждут замков применения: долгое уходит в поток настроек.

use crate::diag::log_line;
use crate::pipeline::sync_singbox;
use crate::state::{load, lock, notify, AppState};
use crate::view::push_state;
use airoute_core::config::Config;
use airoute_core::link::engine::{snapshot_of, Host, Link, Snapshot, View};
use airoute_core::link::{Freeze, FrozenView, LinkEvent, LinkPhase, Targets, Timing};
use airoute_core::platform::{self, Signal};
use airoute_core::relay::switch_target;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

/// Сколько событий помнить.
const EVENTS: usize = 50;
/// График в окне: 120 точек раз в 5 секунд — десять минут.
const POINTS: usize = 120;
const POINT_EVERY: i64 = 5_000;

struct App(AppHandle);

/// Заморозка программ пока не подключена: здесь будет `WindowsFreezer` из airoute_core::freeze.
struct NoFreeze;

impl Freeze for NoFreeze {
    fn freeze(&self) -> Vec<FrozenView> {
        vec![]
    }
    fn thaw(&self) -> usize {
        0
    }
    fn frozen(&self) -> Vec<FrozenView> {
        vec![]
    }
}

/// Создаёт связь, подписывает её на сон, сеть и sing-box и запускает. Один раз, до первого запуска релея.
pub(crate) fn start(app: &AppHandle) {
    let st = app.state::<AppState>();
    let freezer: Arc<dyn Freeze> = Arc::new(NoFreeze);
    let link = Link::new(Arc::new(App(app.clone())), freezer, Targets::default(), Timing::default());
    if st.engine.set(link.clone()).is_err() {
        return;
    }
    // пока релея нет, спрашивать нечего
    link.relay(Some("запускается".into()));
    link.refresh();
    let watched = link.clone();
    platform::watch_signals(move |signal| match signal {
        Signal::Network { up } => watched.network(up),
        Signal::Suspend => watched.suspend(),
        Signal::Resume => watched.resume(),
    });
    let watched = link.clone();
    st.singbox.set_on_exit(Arc::new(move |_| watched.suspect()));
    tauri::async_runtime::spawn(link.run());
}

/// Связь этой программы; None — только в тестах и до запуска.
pub(crate) fn link(app: &AppHandle) -> Option<Link> {
    app.state::<AppState>().engine.get().cloned()
}

impl Host for App {
    fn snapshot(&self) -> Option<Snapshot> {
        let ports = self.0.state::<AppState>().vless_ports();
        load().map(|c| snapshot_of(&c, ports)).map_err(|e| log_line(&e)).ok()
    }

    fn programs_running(&self) -> bool {
        platform::ai_running()
    }

    fn switch(&self, from: &str, to: &str) -> bool {
        match Config::update(|c| Ok(switch_target(c, from, to))) {
            Ok((_, done)) => done,
            Err(e) => {
                log_line(&format!("не удалось сохранить переход на другой прокси: {e}"));
                false
            }
        }
    }

    fn revive(&self) {
        let app = self.0.clone();
        self.0.state::<AppState>().settings.post(move || {
            if let Ok(c) = load() {
                for message in sync_singbox(&app, &c) {
                    log_line(&message);
                }
            }
        });
    }

    fn publish(&self, view: View) {
        let st = self.0.state::<AppState>();
        if view.link.phase != LinkPhase::Off {
            *lock(&st.country) = view.country;
            if !view.ip.is_empty() {
                *lock(&st.ip) = view.ip;
            }
        }
        *lock(&st.link) = view.link;
        *lock(&st.frozen) = view.frozen;
        st.released.store(view.released, Ordering::SeqCst);
        let app = self.0.clone();
        st.settings.post(move || push_state(&app));
    }

    fn event(&self, event: LinkEvent) {
        log_line(&format!("связь: {}", event.text));
        push_event(&mut lock(&self.0.state::<AppState>().events), event.clone());
        let _ = self.0.emit("link_event", event);
    }

    fn notify(&self, title: &str, body: &str) {
        notify(&self.0, title, body);
    }

    fn latency(&self, ms: Option<u64>) {
        let point = (chrono::Utc::now().timestamp_millis(), ms);
        if push_latency(&mut lock(&self.0.state::<AppState>().latency), point) {
            let _ = self.0.emit("latency", point);
        }
    }
}

fn push_event(ring: &mut VecDeque<LinkEvent>, event: LinkEvent) {
    ring.push_back(event);
    while ring.len() > EVENTS {
        ring.pop_front();
    }
}

/// Кольцо задержек для графика. Связь проверяется чаще, чем нужно графику: берётся одна точка на пять секунд,
/// а обрыв виден всегда.
fn push_latency(ring: &mut VecDeque<(i64, Option<u64>)>, point: (i64, Option<u64>)) -> bool {
    let same_step = ring.back().is_some_and(|last| last.0 / POINT_EVERY == point.0 / POINT_EVERY);
    if same_step {
        if point.1.is_some() {
            return false;
        }
        ring.pop_back();
    }
    ring.push_back(point);
    while ring.len() > POINTS {
        ring.pop_front();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_core::link::EventKind;

    #[test]
    fn the_chart_gets_one_point_in_five_seconds_and_every_loss() {
        let mut ring = VecDeque::new();
        // проверка раз в три секунды
        let taken: Vec<bool> = (0..6).map(|i| push_latency(&mut ring, (i * 3_000, Some(1)))).collect();
        assert_eq!(taken, [true, false, true, false, true, true]);
        assert!(push_latency(&mut ring, (16_000, None)), "обрыв заменяет точку того же шага");
        assert_eq!(ring.back(), Some(&(16_000, None)));
        assert_eq!(ring.len(), 4);
        for i in 0..200 {
            push_latency(&mut ring, (20_000 + i * 5_000, Some(2)));
        }
        assert_eq!(ring.len(), POINTS);
    }

    #[test]
    fn only_the_last_events_are_kept() {
        let mut ring = VecDeque::new();
        for i in 0..60 {
            push_event(&mut ring, LinkEvent { ts: i, kind: EventKind::Lost, text: String::new() });
        }
        assert_eq!((ring.len(), ring.front().unwrap().ts, ring.back().unwrap().ts), (50, 10, 59));
    }
}
