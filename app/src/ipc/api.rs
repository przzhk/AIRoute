//! Команды программы.

use super::tauri::{args, call};
use airoute_contract::{
    AppId, AppOffer, Applied, CheckItem, Installable, LatencyPoint, LinkEvent, OptionName, ParsedProxy, RepPage, Reputation, RouteOf,
    ServerDone, ServerLogin, ServerReply, State, Stats, UpdateInfo,
};
use serde::Serialize;
use std::collections::HashMap;
use wasm_bindgen::JsValue;

type Answer<T> = Result<T, String>;

const NONE: JsValue = JsValue::UNDEFINED;

/// Ответ команды, которая ничего не возвращает.
type Done = ();

/// Имя из договора, как его ждёт программа.
fn id(value: impl Serialize) -> JsValue {
    serde_wasm_bindgen::to_value(&value).unwrap_or_default()
}

pub async fn state() -> Answer<State> {
    call("get_state", NONE).await
}

pub async fn ui_ready() -> Answer<Done> {
    call("ui_ready", NONE).await
}

pub async fn parse_proxy(raw: String) -> Answer<ParsedProxy> {
    call("parse_proxy_cmd", args([("raw", raw.into())])).await
}

pub async fn add_proxy(raw: String, name: String) -> Answer<Applied> {
    call("add_proxy", args([("raw", raw.into()), ("name", name.into())])).await
}

pub async fn update_proxy(id: String, raw: String, name: String) -> Answer<Applied> {
    call("update_proxy", args([("id", id.into()), ("raw", raw.into()), ("name", name.into())])).await
}

pub async fn remove_proxy(id: String) -> Answer<Applied> {
    call("remove_proxy", args([("id", id.into())])).await
}

pub async fn set_active(id: String) -> Answer<Applied> {
    call("set_active", args([("id", id.into())])).await
}

pub async fn move_proxy(id: String, up: bool) -> Answer<Applied> {
    call("move_proxy", args([("id", id.into()), ("up", up.into())])).await
}

/// Задержка прокси, мс.
pub async fn ping(id: String) -> Answer<u64> {
    call("ping_proxy", args([("id", id.into())])).await
}

/// Изменить настройку; для togglePower значение — JsValue::NULL.
pub async fn set_option(name: OptionName, value: impl Into<JsValue>) -> Answer<Applied> {
    call("set_option", args([("name", name.to_string().into()), ("value", value.into())])).await
}

pub async fn set_extra_domains(text: String) -> Answer<Applied> {
    call("set_extra_domains", args([("text", text.into())])).await
}

pub async fn run_checks() -> Answer<Vec<CheckItem>> {
    call("run_checks", NONE).await
}

/// Уже известное об адресе выхода: без запросов в сеть.
pub async fn reputation() -> Answer<Reputation> {
    call("get_reputation", NONE).await
}

pub async fn check_reputation() -> Answer<Reputation> {
    call("check_reputation", NONE).await
}

/// Пустой ключ убирает сохранённый.
pub async fn set_reputation_key(key: String) -> Answer<Reputation> {
    call("set_reputation_key", args([("key", key.into())])).await
}

pub async fn open_reputation_page(page: RepPage) -> Answer<Done> {
    call("open_reputation_page", args([("page", id(page))])).await
}

/// Скорость через прокси, Мбит/с.
pub async fn run_speed() -> Answer<f64> {
    call("run_speed", NONE).await
}

pub async fn stats() -> Answer<Stats> {
    call("get_stats", NONE).await
}

pub async fn reset_stats() -> Answer<Done> {
    call("reset_stats", NONE).await
}

pub async fn latency() -> Answer<Vec<LatencyPoint>> {
    call("get_latency", NONE).await
}

/// Значки программ из их exe: id программы → адрес data:.
pub async fn app_icons(refresh: bool) -> Answer<HashMap<AppId, String>> {
    call("get_app_icons", args([("refresh", refresh.into())])).await
}

pub async fn installed_apps() -> Answer<HashMap<AppId, bool>> {
    call("get_installed_apps", NONE).await
}

pub async fn restart_app(app: AppId) -> Answer<String> {
    call("restart_app", args([("id", id(app))])).await
}

pub async fn launch_app(app: AppId) -> Answer<String> {
    call("launch_app", args([("id", id(app))])).await
}

pub async fn turn_off() -> Answer<Applied> {
    call("turn_off", NONE).await
}

/// Закрыть открытые программы перед выключением.
pub async fn close_apps(apps: Vec<AppId>) -> Answer<Done> {
    call("close_apps", args([("ids", id(apps))])).await
}

pub async fn open_log() -> Answer<Done> {
    call("open_log", NONE).await
}

pub async fn open_dir() -> Answer<Done> {
    call("open_dir", NONE).await
}

pub async fn export_settings(path: String, with_passwords: bool) -> Answer<String> {
    call("export_settings", args([("path", path.into()), ("withPasswords", with_passwords.into())])).await
}

pub async fn import_settings(path: String) -> Answer<Applied> {
    call("import_settings", args([("path", path.into())])).await
}

pub async fn check_update() -> Answer<UpdateInfo> {
    call("check_update", NONE).await
}

pub async fn install_update() -> Answer<Done> {
    call("install_update", NONE).await
}

pub async fn toggle_mini() -> Answer<Done> {
    call("toggle_mini", NONE).await
}

pub async fn show_main() -> Answer<Done> {
    call("show_main", NONE).await
}

/// Поставить и подключить инструмент; отклоняется фразой для человека. Ход приходит событием install.
pub async fn install_tool(tool: Installable) -> Answer<Done> {
    call("install_tool", args([("tool", id(tool))])).await
}

pub async fn cancel_install(tool: Installable) -> Answer<Done> {
    call("cancel_install", args([("tool", id(tool))])).await
}

pub async fn app_offers() -> Answer<Vec<AppOffer>> {
    call("app_offers", NONE).await
}

pub async fn open_download_page(app: AppId) -> Answer<Done> {
    call("open_download_page", args([("app", id(app))])).await
}

/// Попробовать прокси сейчас, не дожидаясь назначенной попытки.
pub async fn retry_link() -> Answer<Done> {
    call("retry_link", NONE).await
}

pub async fn release_frozen() -> Answer<Applied> {
    call("release_frozen", NONE).await
}

/// Журнал защиты с запуска программы, новые сверху.
pub async fn events() -> Answer<Vec<LinkEvent>> {
    call("get_events", NONE).await
}

pub async fn route_of(address: String) -> Answer<RouteOf> {
    call("route_of", args([("address", address.into())])).await
}

/// Настройка своего сервера: войти и осмотреть. `trusted` — отпечаток, принятый после смены.
pub async fn server_connect(login: ServerLogin, trusted: Option<String>) -> Answer<ServerReply> {
    call("server_connect", args([("login", id(login)), ("trusted", id(trusted))])).await
}

pub async fn server_new_password(password: String) -> Answer<ServerReply> {
    call("server_new_password", args([("password", password.into())])).await
}

pub async fn server_install() -> Answer<ServerDone> {
    call("server_install", NONE).await
}

pub async fn server_check() -> Answer<ServerDone> {
    call("server_check", NONE).await
}

pub async fn server_remove(server: String, login: ServerLogin, trusted: Option<String>) -> Answer<ServerReply> {
    call("server_remove", args([("id", server.into()), ("login", id(login)), ("trusted", id(trusted))])).await
}

/// Стереть только запись о сервере.
pub async fn server_forget(server: String) -> Answer<Applied> {
    call("server_forget", args([("id", server.into())])).await
}

pub async fn server_cancel(undo: bool) -> Answer<Done> {
    call("server_cancel", args([("undo", undo.into())])).await
}
