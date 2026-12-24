//! Подделка программы для обычного браузера: те же команды и события, что у src-tauri.

use std::future::Future;
use wasm_bindgen::JsValue;

pub fn install() {}

/// Окно открыто в обычном браузере: программы за ним нет.
pub fn active() -> bool {
    js_sys::Reflect::get(&js_sys::global(), &"__TAURI_INTERNALS__".into()).is_ok_and(|v| v.is_undefined())
}

pub fn invoke(cmd: &str, args: JsValue) -> impl Future<Output = Result<JsValue, JsValue>> {
    let _ = (cmd, args);
    std::future::ready(Ok(JsValue::UNDEFINED))
}

pub fn listen(event: &'static str, receive: impl FnMut(JsValue) + 'static) {
    let _ = (event, receive);
}
