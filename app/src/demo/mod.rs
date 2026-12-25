//! Подделка программы для обычного браузера: те же команды и события, что у src-tauri.
//! Подключается только с feature demo. Все состояния открываются адресом, например
//! /?demo=reconnecting&theme=light&view=apps&update=2.8.1
//! Ещё: apps=claude,chatgpt · running= · routed= · tools=claudeCode,codexCli · long=1 · noproxy=1 · setup=1 ·
//! released=1 · freeze=0 · protect=0 · backup=1 · relay=1 · checks=warn|fail|unknown · live=1 · #mini
//! rep=clean|warn|partial|failed · key=1 · ip6=1 (выход по IPv6) · fail=1 (установка не удаётся) · standard=1 (нет прав администратора) · many=1 (60 адресов в группе) · proxies=12 · notraffic=1 ·
//! nosize=1 (сервер не назвал размер обновления) · updatefail=check|install · restart=1 (открытые программы ждут перезапуска)
//! Настройка своего сервера: demo/server.rs

mod bus;
mod commands;
mod console;
pub mod data;
mod internals;
mod js;
mod reputation;
mod rules;
pub mod scenario;
mod server;
mod state;

use airoute_contract::LinkPhase;
use leptos::prelude::{set_interval, set_timeout, window};
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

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

/// Подставить программу, если окно открыто в обычном браузере.
pub fn install(label: &str) {
    if internals::present() {
        return;
    }
    let start = scenario::scenario(param, now());
    state::init(&start.state);
    if param("ip6").is_some() {
        state::replace(&js::object([("ip", "2001:db8:85a3:8d3:1319:8a2e:370:7348".into())]));
    }
    let installed = scenario::APPS.map(|(id, key, ..)| (key, start.installed.contains(&id).into()));
    commands::init(js::object(installed), start.running);
    internals::install(label);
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
