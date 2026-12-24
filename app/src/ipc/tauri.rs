//! Вызов Tauri напрямую: то же, что делает пакет @tauri-apps/api, но без JS и без withGlobalTauri.

use js_sys::{Object, Reflect};
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI_INTERNALS__"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_namespace = ["window", "__TAURI_INTERNALS__"], js_name = transformCallback)]
    fn transform_callback(callback: &js_sys::Function) -> JsValue;
}

/// Аргументы команды: имена как в Rust-команде, но в camelCase.
pub(super) fn args<const N: usize>(pairs: [(&str, JsValue); N]) -> JsValue {
    let object = Object::new();
    for (name, value) in pairs {
        // у обычного объекта запись свойства не отказывает
        let _ = Reflect::set(&object, &name.into(), &value);
    }
    object.into()
}

async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue> {
    #[cfg(feature = "demo")]
    if crate::demo::active() {
        return crate::demo::invoke(cmd, args).await;
    }
    tauri_invoke(cmd, args).await
}

/// Выполнить команду. Ошибка приходит фразой для человека.
pub(super) async fn call<T: DeserializeOwned>(cmd: &str, args: JsValue) -> Result<T, String> {
    let answer = invoke(cmd, args).await.map_err(error_text)?;
    serde_wasm_bindgen::from_value(answer).map_err(|e| format!("{cmd}: {e}"))
}

fn error_text(e: JsValue) -> String {
    e.as_string().or_else(|| e.dyn_ref::<js_sys::Error>().map(|e| e.message().into())).unwrap_or_else(|| format!("{e:?}"))
}

/// Подписка на событие программы, на всю жизнь окна.
pub fn on<T: DeserializeOwned + 'static>(event: &'static str, mut receive: impl FnMut(T) + 'static) {
    let read = move |payload| match serde_wasm_bindgen::from_value(payload) {
        Ok(payload) => receive(payload),
        Err(e) => leptos::logging::error!("событие {event}: {e}"),
    };
    #[cfg(feature = "demo")]
    if crate::demo::active() {
        return crate::demo::listen(event, read);
    }
    let mut read = read;
    let callback = Closure::<dyn FnMut(JsValue)>::new(move |message: JsValue| {
        read(Reflect::get(&message, &"payload".into()).unwrap_or_default());
    });
    let target = args([("kind", "Any".into())]);
    let listen = args([("event", event.into()), ("target", target), ("handler", transform_callback(callback.as_ref().unchecked_ref()))]);
    callback.forget();
    spawn_local(async move {
        if let Err(e) = tauri_invoke("plugin:event|listen", listen).await {
            leptos::logging::error!("подписка на {event}: {}", error_text(e));
        }
    });
}
