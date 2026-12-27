//! Изменение настроек и приведение системы в соответствие с ними.

use crate::commands::tools::notice_stale;
use crate::diag::log_line;
use crate::link_host::link;
use crate::state::{apply_guard, load, lock, notify, AppState};
use crate::view::publish_state;
use airoute_contract::Applied;
use airoute_core::apply::{apply_all, effective, suspend};
use airoute_core::config::Config;
use airoute_core::platform;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub(crate) fn sync_singbox(app: &AppHandle, c: &Config) -> Vec<String> {
    let st = app.state::<AppState>();
    match st.singbox_ports() {
        Some(ports) => st.singbox.sync(&c.proxies, &ports),
        None => vec![],
    }
}

pub(crate) fn reconcile(app: &AppHandle) {
    let _guard = apply_guard();
    if app.state::<AppState>().stopped() {
        return;
    }
    match load() {
        Ok(c) => {
            let st = app.state::<AppState>();
            let before = lock(&st.apply_errors).clone();
            post_apply(app, &c);
            // изменения человека показывает само окно, а запуск и возврат релея — только отсюда
            let news = news(&before, &lock(&st.apply_errors));
            if let Some(text) = news {
                notify(app, "AIRoute: подключено не всё", &text);
            }
        }
        Err(e) => {
            log_line(&e);
            // настройки не читаются, а защита была включена: всё остаётся как есть, иначе сервисы ИИ пошли бы напрямую
            if app.state::<AppState>().protect.load(Ordering::SeqCst) {
                return;
            }
            for msg in suspend(&Config::default()) {
                log_line(&msg);
            }
        }
    }
}

/// После изменения настроек: sing-box, системные настройки, окно и трей. Конфигурацию не пишет.
fn post_apply(app: &AppHandle, c: &Config) -> Applied {
    let st = app.state::<AppState>();
    st.protect.store(c.protect, Ordering::SeqCst);
    let ready = st.relay_ready(c.relay_port) || st.keep_routes(c);
    // до системных настроек: при выключении программы размораживаются, при смене прокси заслонка закрывается сразу
    if let Some(link) = link(app) {
        link.refresh();
    }
    let mut errors = sync_singbox(app, c);
    errors.extend(apply_all(c, ready));
    crate::lifecycle::keep_run_once(app, c, airoute_core::apply::effective(c, ready).system_pac);
    for m in &errors {
        log_line(m);
    }
    // о неготовом релее и пустом списке прокси окно говорит само
    *lock(&st.apply_errors) = if ready && !c.proxies.is_empty() { errors.clone() } else { Vec::new() };
    let state = publish_state(app, c);
    notice_stale(app, c.system_pac, &state.stale);
    Applied { state, msgs: vec![], errors }
}

/// Текст уведомления: ошибки есть и они не те, о которых уже сказано.
fn news(before: &[String], now: &[String]) -> Option<String> {
    (!now.is_empty() && before != now).then(|| now.join("\n"))
}

/// Что делать, когда наш адрес в настройках прокси сняли или заменили.
#[derive(Debug, PartialEq)]
enum Move {
    Nothing,
    Restore,
    /// Заменяют снова и снова: не спорим, только говорим.
    Yield,
}

#[derive(Default)]
struct Defence {
    restored: Option<Instant>,
    yielded: bool,
}

impl Defence {
    const AGAIN: Duration = Duration::from_secs(60);

    fn step(&mut self, displaced: bool, now: Instant) -> Move {
        if !displaced {
            self.yielded = false;
            Move::Nothing
        } else if self.yielded {
            Move::Nothing
        } else if self.restored.is_some_and(|at| now.duration_since(at) < Self::AGAIN) {
            self.yielded = true;
            Move::Yield
        } else {
            self.restored = Some(now);
            Move::Restore
        }
    }
}

/// Следит за настройками прокси Windows: новому подключению (VPN) ставит наш адрес, а снятый или заменённый кем-то
/// при включённой защите возвращает один раз. Вызывается один раз при запуске.
pub(crate) fn watch_system_proxy(app: AppHandle) {
    let defence = Mutex::new(Defence::default());
    platform::watch_proxy_settings(move || proxy_changed(&app, &mut lock(&defence)));
}

fn proxy_changed(app: &AppHandle, defence: &mut Defence) {
    let _guard = apply_guard();
    let st = app.state::<AppState>();
    if st.stopped() {
        return;
    }
    let Ok(c) = load() else { return };
    let ready = st.relay_ready(c.relay_port) || st.keep_routes(&c);
    if !effective(&c, ready).system_pac {
        return;
    }
    match platform::pac_pick_up(c.relay_port) {
        Ok(true) => {
            publish_state(app, &c);
        }
        Ok(false) => {}
        Err(e) => log_line(&format!("прокси нового подключения: {e}")),
    }
    match defence.step(c.protect && platform::pac_displaced(), Instant::now()) {
        Move::Nothing => {}
        Move::Restore => {
            log_line("настройки прокси Windows изменила другая программа: возвращаю");
            notify(app, "AIRoute: настройки прокси изменили", "Другая программа сняла прокси AIRoute в Windows. Возвращаю его.");
            post_apply(app, &c);
        }
        Move::Yield => {
            log_line("настройки прокси Windows снова изменены: не возвращаю");
            notify(app, "AIRoute: прокси в Windows снова сняли",
                   "Браузеры сейчас идут мимо AIRoute. Отключите программу, которая меняет прокси, затем выключите и включите AIRoute.");
            publish_state(app, &c);
        }
    }
}

/// Изменить настройки (атомарно: прочитать, изменить, сохранить) и применить.
/// Ошибка сохранения возвращается окну, система при этом не меняется.
pub(crate) fn commit(app: &AppHandle, f: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Applied, String> {
    let _guard = apply_guard();
    if app.state::<AppState>().stopped() {
        return Err("AIRoute завершает работу".into());
    }
    let (c, _) = Config::update(f).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    Ok(post_apply(app, &c))
}

#[cfg(test)]
mod tests {
    use super::{news, Defence, Move};
    use crate::state::apply_guard;
    use std::time::{Duration, Instant};

    #[test]
    fn a_replaced_proxy_is_restored_once_and_then_left_alone() {
        let start = Instant::now();
        let at = |secs| start + Duration::from_secs(secs);
        let mut d = Defence::default();
        assert_eq!(d.step(false, at(0)), Move::Nothing);
        assert_eq!(d.step(true, at(1)), Move::Restore);
        assert_eq!(d.step(false, at(2)), Move::Nothing, "наша же запись");
        assert_eq!(d.step(true, at(30)), Move::Yield);
        assert_eq!(d.step(true, at(31)), Move::Nothing, "уже сказано");
        assert_eq!(d.step(true, at(500)), Move::Nothing, "не спорим и позже");
        // адрес вернулся (человек включил заново) и его снова сняли спустя время
        assert_eq!(d.step(false, at(600)), Move::Nothing);
        assert_eq!(d.step(true, at(601)), Move::Restore);
    }

    #[test]
    fn errors_are_told_once() {
        let errors = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(news(&[], &errors(&["a", "b"])), Some("a\nb".into()));
        assert_eq!(news(&errors(&["a"]), &errors(&["a"])), None);
        assert_eq!(news(&errors(&["a"]), &errors(&["b"])), Some("b".into()));
        assert_eq!(news(&errors(&["a"]), &[]), None);
    }

    #[test]
    fn simultaneous_apply_cannot_overtake_prior_change() {
        let first = apply_guard();
        let (tx, rx) = std::sync::mpsc::channel();
        let second = std::thread::spawn(move || {
            let _guard = apply_guard();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(std::time::Duration::from_millis(100)).is_err());
        drop(first);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(5)).is_ok());
        second.join().unwrap();
    }
}
