//! Запуск локального релея и наблюдение за тем, что он поднялся.

use crate::diag::{log_line, log_message, startup_log};
use crate::lifecycle::quit;
use crate::pac_guard;
use crate::pipeline::reconcile;
use crate::state::{apply_guard, load, lock, notify, AppState, RelayState};
use crate::view::push_state;
use airoute_core::config::Config;
use airoute_core::relay::{pick_port, relay_alive, Relay};
use std::path::PathBuf;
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
            // снимаем всё, что AIRoute мог оставить, чтобы система не смотрела на мёртвый порт
            reconcile(app);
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
    }
    if let Ok(c) = load() {
        pac_guard::take_port_back(preferred, &c.token);
    }
    let result = listen(app, preferred).and_then(|port| wait_ready(app, port));
    let _guard = apply_guard();
    if st.stopped() {
        return Err("Запуск отменён".into());
    }
    match &result {
        Ok(port) => {
            // до того, как Windows начнёт указывать на PAC
            pac_guard::keep();
            st.set_relay_state(RelayState::Ready(*port));
        }
        Err(e) => {
            stop_listener(app);
            st.set_relay_state(RelayState::Failed(e.clone()));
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
    Config::update(|c| {
        c.relay_port = port;
        Ok(())
    })
    .map_err(|e| format!("не удалось сохранить порт релея: {e}"))?;
    let relay = new_relay(app, port);
    *lock(&st.relay) = Some(relay.clone());
    *lock(&st.listener) = Some(tauri::async_runtime::spawn(relay.serve(listener)));
    Ok(port)
}

fn new_relay(app: &AppHandle, port: u16) -> Relay {
    let mut relay = Relay::new(port, Arc::new(log_message));
    let owner = app.clone();
    relay.on_quit = Some(Arc::new(move || quit(&owner)));
    let owner = app.clone();
    // вызывается из задачи релея: там только передаём работу потоку настроек
    relay.on_switch = Some(Arc::new(move |id| {
        let app = owner.clone();
        owner.state::<AppState>().settings.post(move || announce_switch(&app, id));
    }));
    relay
}

fn announce_switch(app: &AppHandle, id: String) {
    let name = load().ok().and_then(|c| c.proxies.iter().find(|e| e.id == id).map(|e| e.name.clone())).unwrap_or(id);
    notify(app, "Переключился на запасной прокси", &format!("Основной не ответил, теперь работает «{name}»."));
    push_state(app);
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

pub(crate) fn stop_listener(app: &AppHandle) {
    let st = app.state::<AppState>();
    if let Some(task) = lock(&st.listener).take() {
        task.abort();
    }
    *lock(&st.relay) = None;
}

/// Релей перестал отвечать: снимаем интеграции, сообщаем и пробуем поднять заново (не больше трёх раз).
pub(crate) fn relay_lost(app: &AppHandle, port: u16, why: String) {
    let st = app.state::<AppState>();
    {
        let _guard = apply_guard();
        if st.relay_state() != RelayState::Ready(port) {
            return;
        }
        st.set_relay_state(RelayState::Failed(why.clone()));
        stop_listener(app);
    }
    log_line(&why);
    reconcile(app);
    for attempt in 1..=3 {
        std::thread::sleep(Duration::from_secs(2 * attempt));
        if st.stopped() {
            return;
        }
        match start_relay(app, port) {
            Ok(_) => {
                reconcile(app);
                return;
            }
            Err(e) => log_line(&format!("релей не удалось перезапустить: {e}")),
        }
    }
    // выход во время последней попытки — не сбой релея
    if st.stopped() {
        return;
    }
    reconcile(app);
    notify(app, "AIRoute: ошибка релея", "Локальный релей не запустился. Проверьте настройки сети.");
}
