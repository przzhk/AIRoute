//! Подделка программы для обычного браузера: те же команды и события, что у src-tauri.
//! Подключается только с feature demo. Все состояния открываются адресом, например
//! /?demo=reconnecting&theme=light&view=apps&rail=open&update=2.5.1
//! Ещё: apps=claude,chatgpt · running= · routed= · tools=claudeCode,codexCli · long=1 · noproxy=1 · setup=1 ·
//! released=1 · freeze=0 · protect=0 · backup=1 · relay=1 · checks=warn|fail · live=1 · #mini
//! fail=1 (установка не удаётся) · many=1 (60 адресов в группе) · proxies=12 · notraffic=1 ·
//! nosize=1 (сервер не назвал размер обновления) · updatefail=check|install

mod bus;
mod commands;
mod console;
mod data;
mod js;
mod scenario;
mod state;

use leptos::prelude::{set_timeout, window};
use std::time::Duration;

pub use bus::listen;
pub use commands::invoke;

/// Окно открыто в обычном браузере: программы за ним нет.
pub fn active() -> bool {
    js_sys::Reflect::get(&js_sys::global(), &"__TAURI_INTERNALS__".into()).is_ok_and(|v| v.is_undefined())
}

/// Параметр адреса страницы.
pub fn param(name: &str) -> Option<String> {
    let search = window().location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search).ok()?.get(name)
}

fn now() -> i64 {
    js_sys::Date::now() as i64
}

async fn wait(ms: u64) {
    let done = js_sys::Promise::new(&mut |resolve, _| {
        set_timeout(move || drop(resolve.call0(&wasm_bindgen::JsValue::UNDEFINED)), Duration::from_millis(ms));
    });
    // этот промис только разрешается
    let _ = wasm_bindgen_futures::JsFuture::from(done).await;
}

pub fn install() {
    if !active() {
        return;
    }
    let start = scenario::scenario(param, now());
    state::init(&start.state);
    let installed = scenario::APPS.map(|(id, key, ..)| (key, start.installed.contains(&id).into()));
    commands::init(js::object(installed));
    console::install();
}
