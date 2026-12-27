//! Запуск локального релея и наблюдение за тем, что он поднялся.

use crate::diag::{log_line, log_message, startup_log};
use crate::lifecycle::quit;
use crate::link_host::{self, link};
use crate::pac_guard;
use crate::pipeline::reconcile;
use crate::state::{apply_guard, load, lock, notify, AppState, RelayState};
use airoute_core::link::backoff;
use airoute_core::config::Config;
use airoute_core::relay::{pick_port, relay_alive, Relay};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub(crate) fn find_singbox() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    ["sing-box.exe", "sing-box"].iter().map(|n| dir.join(n)).find(|p| p.is_file())
}

/// Первый запуск релея при старте программы и приведение системы в соответствие с настройками.
pub(crate) fn start_in_background(app: AppHandle, preferred: u16) {
    std::thread::spawn(move || {
        startup_log("этап 2: релей, sing-box и системные настройки");
        link_host::start(&app);
        bring_up(&app, preferred);
    });
}

/// Поднимает релей и приводит систему в соответствие с настройками. Ждёт сеть: не в главном и не в рабочем потоке tokio.
pub(crate) fn bring_up(app: &AppHandle, preferred: u16) {
    match start_relay(app, preferred) {
        Ok(port) => {
            startup_log(&format!("релей 127.0.0.1:{port} готов"));
            reconcile(app);
        }
        Err(e) => {
            startup_log(&format!("релей не запустился: {e}"));
            // без защиты снимаем всё, что AIRoute мог оставить, чтобы система не смотрела на мёртвый порт
            reconcile(app);
            // с защитой подключение остаётся, и релей поднимают дальше
            if load().is_ok_and(|c| c.protect) && !app.state::<AppState>().stopped() {
                let app = app.clone();
                std::thread::spawn(move || restart_relay(&app, preferred));
            }
            // «Запуск отменён» при выходе из программы — не сбой, сообщать о нём нечего
            if !app.state::<AppState>().stopped() {
                notify(app, "AIRoute: прокси не работает", &format!("Не запустился локальный релей: {e}. Проверьте настройки сети."));
            }
        }
    }
}

/// Запускает релей и ждёт, пока он ответит на /health. Только после этого он считается готовым.
fn start_relay(app: &AppHandle, preferred: u16) -> Result<u16, String> {
    let st = app.state::<AppState>();
    {
        let _guard = apply_guard();
        if st.stopped() {
            return Err("AIRoute завершает работу".into());
        }
        st.set_relay_state(RelayState::Starting);
        // до просьбы к сторожу: своя замена отвечает так же, как он. Всё под замком: сторожа, которому порт только что
        // передала остановка для обновления, просить уйти нельзя
        st.free_port();
        if let Ok(c) = load() {
            pac_guard::take_port_back(preferred, &c.token);
        }
    }
    let result = listen(app, preferred).and_then(|port| wait_ready(app, port));
    let _guard = apply_guard();
    if let Some(link) = link(app) {
        link.relay(result.as_ref().err().cloned());
    }
    if st.stopped() {
        return Err("Запуск отменён".into());
    }
    match &result {
        Ok(port) => {
            // до того, как Windows начнёт указывать на PAC
            pac_guard::keep(*port);
            st.set_relay_state(RelayState::Ready(*port));
        }
        Err(e) => {
            stop_listener(app);
            st.set_relay_state(RelayState::Failed(e.clone()));
            // программу могут закрыть, пока релея нет: порт тогда займёт сторож
            pac_guard::keep(hold_port(&st, preferred));
        }
    }
    result
}

/// Занять порт, запомнить его в настройках и начать принимать соединения.
fn listen(app: &AppHandle, preferred: u16) -> Result<u16, String> {
    // сокет сразу регистрируется в общей асинхронной среде, в которой релей и будет работать
    let (listener, port) = tauri::async_runtime::block_on(pick_port(preferred))?;
    let _guard = apply_guard();
    let st = app.state::<AppState>();
    if st.relay_state() != RelayState::Starting {
        return Err("Запуск отменён".into());
    }
    save_port(app, port, preferred).map_err(|e| format!("не удалось сохранить порт релея: {e}"))?;
    let relay = new_relay(app, port);
    *lock(&st.relay) = Some(relay.clone());
    let notice = Ended(app.clone(), port);
    *lock(&st.listener) = Some(tauri::async_runtime::spawn(async move {
        let _notice = notice;
        relay.serve(listener).await;
    }));
    Ok(port)
}

/// Запоминает порт релея. Файл настроек, испорченный уже на ходу, чинится здесь же, как при запуске: иначе релей
/// не поднимется, пока программу не перезапустят.
fn save_port(app: &AppHandle, port: u16, preferred: u16) -> Result<(), String> {
    let save = || {
        Config::update(|c| {
            c.relay_port = port;
            Ok(())
        })
    };
    let Err(e) = save() else { return Ok(()) };
    if let Ok(Some(said)) = Config::recover() {
        log_line(&said);
        notify(app, "AIRoute: настройки восстановлены", &said);
        return save().map(drop);
    }
    // порт тот же, что уже записан: релею незачем стоять из-за файла, который сейчас не пишется
    if port == preferred {
        log_line(&format!("порт релея не перезаписан: {e}"));
        return Ok(());
    }
    Err(e)
}

/// Замечает конец слушателя сразу, а не на следующем обходе. Остановленный нарочно релей `relay_lost` пропускает:
/// к этому времени его состояние уже не «готов».
struct Ended(AppHandle, u16);

impl Drop for Ended {
    fn drop(&mut self) {
        let (app, port) = (self.0.clone(), self.1);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            // конец прежнего слушателя, когда уже работает новый, — не сбой
            if !app.state::<AppState>().listener_running() {
                relay_lost(&app, port, "Локальный релей остановился".into());
            }
        });
    }
}

fn new_relay(app: &AppHandle, port: u16) -> Relay {
    let mut relay = Relay::new(port, Arc::new(log_message));
    let owner = app.clone();
    relay.on_quit = Some(Arc::new(move || quit(&owner)));
    if let Some(link) = link(app) {
        relay.gate = link.gate();
    }
    relay
}

fn wait_ready(app: &AppHandle, port: u16) -> Result<u16, String> {
    let st = app.state::<AppState>();
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(5) && st.listener_running() {
        if relay_alive(port) && st.listener_running() {
            return Ok(port);
        }
        if matches!(st.relay_state(), RelayState::Failed(_) | RelayState::Stopped) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(format!("релей на порту {port} не ответил"))
}

/// Занимает заменой порт, который теперь записан в настройках (запуск мог сменить его), иначе `port`. Возвращает его.
fn hold_port(st: &AppState, port: u16) -> u16 {
    let c = load().ok();
    let port = c.as_ref().map(|c| c.relay_port).filter(|&p| p > 0).unwrap_or(port);
    st.hold_port(port, c.map(|c| c.token).unwrap_or_default());
    port
}

pub(crate) fn stop_listener(app: &AppHandle) {
    let st = app.state::<AppState>();
    st.free_port();
    if let Some(task) = lock(&st.listener).take() {
        task.abort();
    }
    *lock(&st.relay) = None;
}

/// Релей перестал отвечать: сообщаем и поднимаем заново. С защитой подключение программ не снимается, и попытки
/// идут без конца; без неё всё, как раньше: настройки снимаются, попыток три.
pub(crate) fn relay_lost(app: &AppHandle, port: u16, why: String) {
    let st = app.state::<AppState>();
    {
        let _guard = apply_guard();
        if st.relay_state() != RelayState::Ready(port) {
            return;
        }
        st.set_relay_state(RelayState::Failed(why.clone()));
        stop_listener(app);
        hold_port(&st, port);
    }
    log_line(&why);
    if let Some(link) = link(app) {
        link.relay(Some(why));
    }
    reconcile(app);
    restart_relay(app, port);
}

/// Поднимает релей после сбоя, всё реже. Без защиты — три раза, с ней — пока не получится.
fn restart_relay(app: &AppHandle, port: u16) {
    /// Релей уже поднимают: два таких цикла оставили бы два слушателя.
    static RUNNING: AtomicBool = AtomicBool::new(false);
    let st = app.state::<AppState>();
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let mut attempt = 0;
    loop {
        attempt += 1;
        std::thread::sleep(backoff(attempt));
        {
            // под замком состояния: иначе новый сбой мог бы застать цикл ещё идущим, а он уже уходит
            let _guard = apply_guard();
            // выход из программы или релей уже поднял кто-то другой
            if !matches!(st.relay_state(), RelayState::Failed(_)) {
                RUNNING.store(false, Ordering::SeqCst);
                return;
            }
        }
        match start_relay(app, port) {
            Ok(_) => {
                RUNNING.store(false, Ordering::SeqCst);
                reconcile(app);
                return;
            }
            Err(e) => log_line(&format!("релей не удалось перезапустить: {e}")),
        }
        let protect = load().map(|c| c.protect).unwrap_or(true);
        if st.stopped() || !retry_relay(protect, attempt) {
            break;
        }
        if attempt == 3 {
            notify(app, "AIRoute: ошибка релея", "Локальный релей не запускается, пробую снова. Сервисы ИИ пока закрыты.");
        }
    }
    RUNNING.store(false, Ordering::SeqCst);
    // выход во время последней попытки — не сбой релея
    if st.stopped() {
        return;
    }
    reconcile(app);
    notify(app, "AIRoute: ошибка релея", "Локальный релей не запустился. Проверьте настройки сети.");
}

/// Пробовать ли поднять релей ещё раз после неудачной попытки с номером `attempt`.
fn retry_relay(protect: bool, attempt: u32) -> bool {
    protect || attempt < 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_protection_the_relay_is_restarted_without_end() {
        assert!(retry_relay(false, 1) && retry_relay(false, 2) && !retry_relay(false, 3));
        assert!(retry_relay(true, 3) && retry_relay(true, 1000));
    }
}
