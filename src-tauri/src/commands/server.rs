//! Настройка своего сервера: вход, план, установка, уборка. Шаги и решения — в airoute_core::server, здесь окно,
//! настройки и срок жизни входа: пароль держится, только пока он нужен идущему делу.

use crate::commands::proxies::forget_proxy;
use crate::diag::log_line;
use crate::pipeline::commit;
use crate::queue::in_settings;
use crate::state::{load, lock, AppState};
use airoute_contract::{Applied, ServerDone, ServerLogin, ServerReply};
use airoute_core::config::ServerRecord;
use airoute_core::proxy::parse_proxy;
use airoute_core::server::{self, Cancel, Fail, Link, Login, Network, Opened, Outcome, Server};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex as Turn;
use zeroize::Zeroizing;

/// Сколько вход ждёт человека.
const IDLE: Duration = Duration::from_secs(600);

/// Ради чего вошли на сервер.
enum Purpose {
    Setup,
    Remove(String),
}

/// Вход, который ждёт следующей команды.
enum Held {
    /// Хостинг требует новый пароль.
    Expired { login: Login, fingerprint: String, purpose: Purpose },
    Open(Box<Server>),
}

/// Одна настройка за раз: команды выполняются по очереди.
static HELD: Turn<Option<Held>> = Turn::const_new(None);
/// «Отмена» идущей команды.
static CANCEL: Mutex<Option<Cancel>> = Mutex::new(None);
/// Номер последней законченной команды: по нему видно, что вход с тех пор не трогали.
static USED: AtomicU64 = AtomicU64::new(0);
/// Отпечатки серверов, виденные с запуска программы: сервер ещё не в настройках, а подмена уже заметна.
static SEEN: Mutex<Vec<(String, u16, String)>> = Mutex::new(Vec::new());

fn world(app: &AppHandle) -> Network {
    let active = load().ok().and_then(|c| c.active_proxy().cloned());
    let via = active.zip(app.state::<AppState>().singbox_ports());
    let window = app.clone();
    Network::new(crate::relay_host::find_singbox(), via, Box::new(move |progress| {
        let _ = window.emit("server", progress);
    }))
}

fn begin() -> Cancel {
    let cancel = Cancel::default();
    *lock(&CANCEL) = Some(cancel.clone());
    cancel
}

fn stop_running() {
    if let Some(cancel) = lock(&CANCEL).as_ref() {
        cancel.cancel();
    }
}

async fn close(held: Option<Held>) {
    if let Some(Held::Open(server)) = held {
        server.close().await;
    }
}

/// Команда закончилась: если вход остался, через `IDLE` без дела он закроется.
fn idle(held: &Option<Held>) {
    if held.is_none() {
        return;
    }
    let turn = USED.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(IDLE).await;
        let mut held = HELD.lock().await;
        if USED.load(Ordering::SeqCst) == turn {
            close(held.take()).await;
        }
    });
}

/// Окно закрыли: идущее дело доводится до конца, а вход после него не остаётся.
pub(crate) fn on_window_closed() {
    tauri::async_runtime::spawn(async { close(HELD.lock().await.take()).await });
}

/// Отпечаток, которому верить: из настроек, а для нового сервера — виденный с запуска программы.
fn known(host: &str, port: u16) -> Result<Option<String>, String> {
    let saved = load()?.servers.into_iter().find(|s| s.at(host, port)).map(|s| s.fingerprint);
    Ok(saved.or_else(|| lock(&SEEN).iter().find(|s| s.0 == host && s.1 == port).map(|s| s.2.clone())))
}

fn remember(server: &Server) {
    let (host, port) = (server.login.host.clone(), server.login.port);
    let mut seen = lock(&SEEN);
    seen.retain(|s| !(s.0 == host && s.1 == port));
    seen.push((host, port, server.fingerprint().to_string()));
}

/// Неудача, на которую окно отвечает вопросом, а не текстом ошибки.
fn question(fail: Fail) -> Result<ServerReply, String> {
    match fail {
        Fail::KeyLocked => Ok(ServerReply::KeyLocked),
        Fail::HostKeyChanged(fingerprint) => Ok(ServerReply::KeyChanged { fingerprint }),
        e => Err(e.to_string()),
    }
}

/// Вошли: дальше то, ради чего входили.
async fn entered(app: &AppHandle, held: &mut Option<Held>, mut server: Box<Server>, purpose: Purpose, cancel: &Cancel) -> Result<ServerReply, String> {
    remember(&server);
    match purpose {
        Purpose::Setup => match server.plan(&world(app), cancel).await {
            Ok(plan) => {
                *held = Some(Held::Open(server));
                Ok(ServerReply::Ready(plan))
            }
            Err(e) => {
                server.close().await;
                Err(e.to_string())
            }
        },
        Purpose::Remove(id) => take_away(app, server, id).await.map(|a| ServerReply::Removed(Box::new(a))),
    }
}

async fn log_in(app: &AppHandle, held: &mut Option<Held>, login: Login, trusted: Option<String>, purpose: Purpose) -> Result<ServerReply, String> {
    let cancel = begin();
    match server::open(&world(app), login, trusted.as_deref(), &cancel).await {
        Ok(Opened::Open(server)) => entered(app, held, server, purpose, &cancel).await,
        Ok(Opened::Expired { login, fingerprint }) => {
            *held = Some(Held::Expired { login, fingerprint, purpose });
            Ok(ServerReply::NewPassword)
        }
        Err(e) => question(e),
    }
}

#[tauri::command]
pub(crate) async fn server_connect(app: AppHandle, login: ServerLogin, trusted: Option<String>) -> Result<ServerReply, String> {
    let login = Login::new(login).map_err(|e| e.to_string())?;
    stop_running();
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    close(held.take()).await;
    let trusted = match trusted {
        Some(accepted) => Some(accepted),
        None => known(&login.host, login.port)?,
    };
    let reply = log_in(&app, &mut held, login, trusted, Purpose::Setup).await;
    idle(&held);
    reply
}

#[tauri::command]
pub(crate) async fn server_new_password(app: AppHandle, password: String) -> Result<ServerReply, String> {
    let password = Zeroizing::new(password);
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    let (login, fingerprint, purpose) = match held.take() {
        Some(Held::Expired { login, fingerprint, purpose }) => (login, fingerprint, purpose),
        other => {
            *held = other;
            return Err(Fail::Closed.to_string());
        }
    };
    let cancel = begin();
    let reply = match server::change_password(&world(&app), &login, &fingerprint, password, &cancel).await {
        Ok(Opened::Open(server)) => entered(&app, &mut held, server, purpose, &cancel).await,
        Ok(Opened::Expired { .. }) => Err(Fail::WeakPassword.to_string()),
        Err(e) => {
            // новый пароль не подошёл: можно придумать другой, не вводя всё заново
            if matches!(e, Fail::Input(_) | Fail::WeakPassword) {
                *held = Some(Held::Expired { login, fingerprint, purpose });
            }
            question(e)
        }
    };
    idle(&held);
    reply
}

/// Добавляет рабочие прокси в список и запоминает сервер.
async fn adopt(app: &AppHandle, server: &Server, links: Vec<Link>) -> Result<Applied, String> {
    let record = ServerRecord {
        host: server.login.host.clone(),
        port: server.login.port,
        user: server.login.user.clone(),
        fingerprint: server.fingerprint().to_string(),
        ..Default::default()
    };
    let links = links.into_iter().map(|l| Ok((parse_proxy(&l.url)?, l.works))).collect::<Result<Vec<_>, String>>()?;
    in_settings(app.clone(), move |app| {
        let mut applied = commit(app, |c| {
            c.adopt_server(record, links);
            Ok(())
        })?;
        applied.msgs.push("Сервер настроен, прокси добавлен в список.".into());
        Ok(applied)
    })
    .await
}

/// Чем кончились установка или повторная проверка.
async fn finish(app: &AppHandle, held: &mut Option<Held>, done: Result<Outcome, Fail>) -> Result<ServerDone, String> {
    match done {
        Ok(Outcome::Works(links)) => {
            let Some(Held::Open(server)) = held.take() else { return Err(Fail::Closed.to_string()) };
            let applied = adopt(app, &server, links).await;
            server.close().await;
            applied.map(|a| ServerDone::Works(Box::new(a)))
        }
        // вход остаётся: порт можно открыть и проверить снова или убрать поставленное
        Ok(Outcome::PortClosed(port)) => Ok(ServerDone::PortClosed { port }),
        Ok(Outcome::Slowed) => Ok(ServerDone::Slowed),
        Err(e) => {
            close(held.take()).await;
            log_line(&format!("настройка сервера не удалась: {e}"));
            Err(e.to_string())
        }
    }
}

#[tauri::command]
pub(crate) async fn server_install(app: AppHandle) -> Result<ServerDone, String> {
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    let cancel = begin();
    let Some(Held::Open(server)) = held.as_mut() else { return Err(Fail::Closed.to_string()) };
    let done = server.install(&world(&app), &cancel).await;
    let reply = finish(&app, &mut held, done).await;
    idle(&held);
    reply
}

#[tauri::command]
pub(crate) async fn server_check(app: AppHandle) -> Result<ServerDone, String> {
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    let cancel = begin();
    let Some(Held::Open(server)) = held.as_mut() else { return Err(Fail::Closed.to_string()) };
    let done = server.check(&world(&app), &cancel).await;
    let reply = finish(&app, &mut held, done).await;
    idle(&held);
    reply
}

/// Убирает своё с сервера, а прокси и запись о нём — из настроек.
async fn take_away(app: &AppHandle, mut server: Box<Server>, id: String) -> Result<Applied, String> {
    let found = server.remove(&world(app)).await;
    server.close().await;
    let found = found.map_err(|e| e.to_string())?;
    in_settings(app.clone(), move |app| {
        let mut applied = commit(app, |c| {
            if let Some(record) = c.servers.iter().find(|s| s.id == id) {
                for proxy in c.server_proxies(record) {
                    forget_proxy(c, &proxy);
                }
            }
            c.servers.retain(|s| s.id != id);
            Ok(())
        })?;
        let said = if found { "Прокси убран с сервера и из списка." } else { "На сервере его уже не было. Прокси убран из списка." };
        applied.msgs.push(said.into());
        Ok(applied)
    })
    .await
}

#[tauri::command]
pub(crate) async fn server_remove(app: AppHandle, id: String, login: ServerLogin, trusted: Option<String>) -> Result<ServerReply, String> {
    let login = Login::new(login).map_err(|e| e.to_string())?;
    let record = load()?.servers.into_iter().find(|s| s.id == id).ok_or("Этот сервер уже убран из списка.")?;
    stop_running();
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    close(held.take()).await;
    // отпечаток из настроек: убрать с чужого сервера по ошибке адреса не выйдет
    let trusted = trusted.unwrap_or(record.fingerprint);
    let reply = log_in(&app, &mut held, login, Some(trusted), Purpose::Remove(id)).await;
    idle(&held);
    reply
}

#[tauri::command]
pub(crate) async fn server_forget(app: AppHandle, id: String) -> Result<Applied, String> {
    in_settings(app, move |app| {
        commit(app, |c| {
            c.servers.retain(|s| s.id != id);
            Ok(())
        })
    })
    .await
}

/// «Отмена», «Назад» и «Убрать с сервера»: прерывает идущее и закрывает вход. С сервера убирает только по `undo`:
/// «Назад» не должна стирать найденную там установку, которой может пользоваться другой компьютер.
#[tauri::command]
pub(crate) async fn server_cancel(app: AppHandle, undo: bool) -> Result<(), String> {
    stop_running();
    let mut held = HELD.lock().await;
    let _window = crate::window::hold();
    match held.take() {
        Some(Held::Open(mut server)) if undo && server.installed() => {
            // сервер, прокси которого уже есть в списке, отсюда не трогается: им пользуются
            if load()?.servers.iter().any(|s| s.at(&server.login.host, server.login.port)) {
                *held = Some(Held::Open(server));
                idle(&held);
                return Err("Прокси этого сервера уже в списке: уберите его с сервера в разделе «Прокси».".into());
            }
            let removed = server.remove(&world(&app)).await.map(drop);
            server.close().await;
            removed.map_err(|e| e.to_string())
        }
        None if undo => Err(Fail::Closed.to_string()),
        other => {
            close(other).await;
            Ok(())
        }
    }
}
