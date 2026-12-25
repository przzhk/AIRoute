//! Изменение настроек и приведение системы в соответствие с ними.

use crate::commands::tools::notice_stale;
use crate::diag::log_line;
use crate::link_host::link;
use crate::state::{apply_guard, load, AppState};
use crate::view::publish_state;
use airoute_contract::Applied;
use airoute_core::apply::{apply_all, suspend};
use airoute_core::config::Config;
use std::sync::atomic::Ordering;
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
            post_apply(app, &c);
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
    let mut msgs = sync_singbox(app, c);
    msgs.extend(apply_all(c, ready));
    crate::lifecycle::keep_run_once(app, c, airoute_core::apply::effective(c, ready).system_pac);
    for m in &msgs {
        log_line(m);
    }
    let state = publish_state(app, c);
    notice_stale(app, c.system_pac, &state.stale);
    Applied { state, msgs }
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
    use crate::state::apply_guard;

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
