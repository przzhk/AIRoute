//! Подделка настройки своего сервера. Случай выбирается словом в адресе сервера или параметром ?server=:
//! silent (не отвечает) · wrong (пароль) · changed (отпечаток) · newpass · key (ключ с паролем) · blocked ·
//! busy (порт занят) · installed · lost (обрыв установки) · closed (порт закрыт) · slow · stuck (не кончается).
//! own=1 в адресе страницы — у прокси p2 уже есть запись о сервере.

use super::js::{get, object, to_js};
use super::{bus, param, rules, state, wait};
use airoute_contract::{
    ServerAuth, ServerDone, ServerLogin, ServerPlan, ServerProgress, ServerReply, ServerStep, ServerView, State, SERVER_CANCELLED,
};
use std::cell::{Cell, RefCell};
use wasm_bindgen::JsValue;

thread_local! {
    static HOST: RefCell<String> = RefCell::default();
    /// Сервер, который убирают, если вход прервался вопросом.
    static REMOVING: RefCell<Option<String>> = const { RefCell::new(None) };
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    static CANCELLED: Cell<bool> = const { Cell::new(false) };
    static TRIED: Cell<bool> = const { Cell::new(false) };
    static PASSWORD_CHANGED: Cell<bool> = const { Cell::new(false) };
}

const FINGERPRINT: &str = "SHA256:q3bJ0c7mTgkYH3m5w1Vn8Qy2xPZr4LaE9sDfUoKi6hA";

fn case(name: &str) -> bool {
    param("server").as_deref() == Some(name) || HOST.with_borrow(|host| host.contains(name))
}

async fn step(step: ServerStep, percent: Option<u8>, ms: u64) -> Result<(), JsValue> {
    bus::emit("server", &to_js(&ServerProgress { step, percent }));
    for _ in 0..ms / 50 {
        if CANCELLED.get() {
            return Err(SERVER_CANCELLED.into());
        }
        wait(50).await;
    }
    Ok(())
}

fn refuse(text: &str) -> Result<ServerReply, JsValue> {
    Err(text.into())
}

/// Вход и всё, что может его остановить; после него — осмотр или уборка.
async fn enter(login: ServerLogin, trusted: Option<String>) -> Result<ServerReply, JsValue> {
    if HOST.with_borrow(|host| *host != login.host) {
        TRIED.set(false);
        PASSWORD_CHANGED.set(false);
        HOST.set(login.host.clone());
    }
    step(ServerStep::Connect, None, 800).await?;
    if case("silent") {
        return refuse("Сервер не отвечает. Проверьте адрес и порт и что сервер включён. Иногда адрес заблокирован у вашего провайдера.");
    }
    if case("changed") && trusted.is_none() {
        return Ok(ServerReply::KeyChanged { fingerprint: FINGERPRINT.replace('q', "Z") });
    }
    if let ServerAuth::Key { passphrase, .. } = &login.auth {
        if case("key") && (passphrase.is_empty() || passphrase == "wrong") {
            return Ok(ServerReply::KeyLocked);
        }
    }
    if case("wrong") {
        return refuse(
            "Сервер не принял имя или пароль. Если они верные, на сервере может быть запрещён вход под root по паролю. Уточните это у хостинга.",
        );
    }
    if case("newpass") && !PASSWORD_CHANGED.get() {
        return Ok(ServerReply::NewPassword);
    }
    proceed().await
}

async fn proceed() -> Result<ServerReply, JsValue> {
    if let Some(id) = REMOVING.with_borrow(Clone::clone) {
        step(ServerStep::Remove, None, 1200).await?;
        if param("server").as_deref() == Some("lost") {
            return refuse("Связь с сервером прервалась. Попробуйте ещё раз: начатое не потеряется.");
        }
        return Ok(ServerReply::Removed(Box::new(applied(|state| remove(state, &id))?)));
    }
    step(ServerStep::Inspect, None, 1000).await?;
    if case("blocked") {
        return refuse("Сервер находится в стране, откуда сервисы ИИ не работают (RU). Нужен сервер в другой стране.");
    }
    let busy = case("busy");
    Ok(ServerReply::Ready(ServerPlan {
        fingerprint: FINGERPRINT.into(),
        system: "Debian 12".into(),
        country: if case("nocountry") { String::new() } else { "NL".into() },
        port: if busy { 8443 } else { 443 },
        installed: case("installed"),
        notes: if busy {
            vec![
                "Порт 443 занят программой nginx. Её не трогаем, прокси будет на порту 8443.".into(),
                "Включён файрвол ufw: программа откроет в нём только свой порт.".into(),
            ]
        } else if case("nocountry") {
            vec!["Страну сервера узнать не удалось, поэтому пока неизвестно, открываются ли из неё сервисы ИИ. Проверим ещё раз вместе со связью.".into()]
        } else {
            vec![]
        },
    }))
}

fn remove(state: &mut State, id: &str) {
    let gone: Vec<String> = state.servers.iter().filter(|s| s.id == id).flat_map(|s| s.proxies.clone()).collect();
    gone.iter().for_each(|proxy| rules::remove_proxy(state, proxy));
    state.servers.retain(|s| s.id != id);
}

/// Изменить «программу» и ответить, как она: новое состояние и без сообщений.
fn applied(edit: impl FnOnce(&mut State)) -> Result<airoute_contract::Applied, JsValue> {
    let mut now = state::read()?;
    edit(&mut now);
    let patch = object([("active", to_js(&now.active)), ("proxies", to_js(&now.proxies)), ("servers", to_js(&now.servers))]);
    state::next(&patch);
    Ok(airoute_contract::Applied { state: state::read()?, msgs: vec![], errors: vec![] })
}

fn add(state: &mut State) {
    let host = HOST.with_borrow(Clone::clone);
    let host = if host.contains(':') { format!("[{host}]") } else { host };
    let mut ids = vec![];
    for name in ["Свой сервер", "Свой сервер · запасной путь"] {
        rules::add_proxy(state, &format!("vless://{host}:443"), name);
        ids.extend(state.proxies.last().map(|p| p.id.clone()));
    }
    let server = ServerView { id: "s2".into(), host: HOST.with_borrow(Clone::clone), port: 22, user: "root".into(), proxies: ids };
    state.servers.push(server);
}

async fn install() -> Result<ServerDone, JsValue> {
    for percent in (0..=100).step_by(20) {
        step(ServerStep::Download, Some(percent), 200).await?;
    }
    step(ServerStep::Install, None, 1500).await?;
    if case("stuck") {
        loop {
            step(ServerStep::Install, None, 1000).await?;
        }
    }
    if case("lost") && !TRIED.replace(true) {
        return Err("Связь с сервером прервалась. Попробуйте ещё раз: начатое не потеряется.".into());
    }
    check().await
}

async fn check() -> Result<ServerDone, JsValue> {
    step(ServerStep::Check, None, 1200).await?;
    if case("slow") {
        return Ok(ServerDone::Slowed);
    }
    // порт «открывают» со второй проверки
    if case("closed") && !TRIED.replace(true) {
        return Ok(ServerDone::PortClosed { port: 443 });
    }
    Ok(ServerDone::Works(Box::new(applied(add)?)))
}

async fn command(cmd: &str, args: &JsValue) -> Result<JsValue, JsValue> {
    let text = |name| get(args, name).as_string();
    let login = || serde_wasm_bindgen::from_value::<ServerLogin>(get(args, "login"));
    Ok(match cmd {
        "server_connect" => {
            REMOVING.set(None);
            to_js(&enter(login()?, text("trusted")).await?)
        }
        "server_remove" => {
            REMOVING.set(text("id"));
            to_js(&enter(login()?, text("trusted")).await?)
        }
        "server_new_password" => {
            PASSWORD_CHANGED.set(true);
            step(ServerStep::Connect, None, 800).await?;
            to_js(&proceed().await?)
        }
        "server_install" => to_js(&install().await?),
        "server_check" => to_js(&check().await?),
        "server_forget" => {
            let id = text("id").unwrap_or_default();
            to_js(&applied(|state| state.servers.retain(|s| s.id != id))?)
        }
        _ => JsValue::UNDEFINED,
    })
}

pub async fn invoke(cmd: &str, args: &JsValue) -> Result<JsValue, JsValue> {
    if cmd == "server_cancel" {
        if RUNNING.get() {
            CANCELLED.set(true);
        } else {
            CANCELLED.set(false);
            if get(args, "undo").as_bool() == Some(true) {
                step(ServerStep::Remove, None, 900).await?;
            }
        }
        return Ok(JsValue::UNDEFINED);
    }
    CANCELLED.set(false);
    RUNNING.set(true);
    let answer = command(cmd, args).await;
    RUNNING.set(false);
    answer
}
