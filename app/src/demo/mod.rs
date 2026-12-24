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
mod rules;
mod scenario;
mod state;

use airoute_contract::LinkPhase;
use leptos::prelude::{set_interval, set_timeout, window};
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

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
    commands::init(js::object(installed), start.running);
    start_events();
    console::install();
}

/// События, которые программа шлёт сама: найденное обновление и, с live=1, свежие замеры и трафик.
fn start_events() {
    if let Some(version) = param("update") {
        spawn_local(async {
            wait(300).await;
            bus::emit("update", &js::to_js(&commands::release(version)));
        });
    }
    if param("live").is_some() {
        every(5000, || {
            let Some(&(ts, ms)) = data::latency(now()).last() else { return };
            let Ok(state) = state::read() else { return };
            let lost = matches!(state.link.phase, LinkPhase::Reconnecting | LinkPhase::Offline);
            if state.link.phase != LinkPhase::Off {
                bus::emit("latency", &js::to_js(&(ts, ms.filter(|_| !lost))));
            }
        });
        every(2000, || bus::emit("stats", &js::to_js(&data::stats(now()))));
    }
}

fn every(ms: u64, task: impl Fn() + 'static) {
    set_interval(task, Duration::from_millis(ms));
}
