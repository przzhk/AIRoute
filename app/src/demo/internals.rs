//! window.__TAURI_INTERNALS__ без Tauri: окно зовёт команды тем же путём, что и в программе.

use super::js::{get, object, set};
use super::{bus, commands};
use js_sys::Function;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

const NAME: &str = "__TAURI_INTERNALS__";

/// За окном настоящая программа, или скрипт снимков подставил свою.
pub fn present() -> bool {
    !get(&js_sys::global(), NAME).is_undefined()
}

pub fn install(label: &str) {
    let invoke = Closure::<dyn Fn(String, JsValue) -> js_sys::Promise>::new(|cmd: String, args: JsValue| {
        future_to_promise(async move {
            if cmd == "plugin:event|listen" {
                bus::listen(get(&args, "event").as_string().unwrap_or_default(), get(&args, "handler").unchecked_into());
                return Ok(JsValue::UNDEFINED);
            }
            commands::invoke(&cmd, args).await
        })
    });
    // Tauri отдаёт номер обработчика, а здесь хватает его самого
    let transform_callback = Closure::<dyn Fn(Function) -> Function>::new(|callback| callback);
    let window = object([("label", label.into())]);
    let internals = object([
        ("invoke", invoke.into_js_value()),
        ("transformCallback", transform_callback.into_js_value()),
        ("metadata", object([("currentWindow", window.into())]).into()),
    ]);
    set(&js_sys::global(), NAME, &internals);
}
