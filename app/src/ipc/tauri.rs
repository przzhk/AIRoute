//! Вызов Tauri напрямую: то же, что делает пакет @tauri-apps/api, но без JS и без withGlobalTauri.

use js_sys::{Object, Reflect};
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI_INTERNALS__"], catch)]
    async fn invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;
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

/// Выполнить команду. Ошибка приходит фразой для человека.
pub(super) async fn call<T: DeserializeOwned>(cmd: &str, args: JsValue) -> Result<T, String> {
    let answer = invoke(cmd, args).await.map_err(error_text)?;
    serde_wasm_bindgen::from_value(answer).map_err(|e| format!("{cmd}: {e}"))
}

fn error_text(e: JsValue) -> String {
    e.as_string().or_else(|| e.dyn_ref::<js_sys::Error>().map(|e| e.message().into())).unwrap_or_else(|| format!("{e:?}"))
}

/// Подписка на событие программы, на всю жизнь окна.
pub fn on<T: DeserializeOwned + 'static>(event: &'static str, receive: impl FnMut(T) + 'static) {
    spawn_local(listen(event, receive));
}

/// То же с ожиданием: после него события уже не пропадают.
pub async fn listen<T: DeserializeOwned + 'static>(event: &'static str, mut receive: impl FnMut(T) + 'static) {
    let callback = Closure::<dyn FnMut(JsValue)>::new(move |message: JsValue| {
        match serde_wasm_bindgen::from_value(Reflect::get(&message, &"payload".into()).unwrap_or_default()) {
            Ok(payload) => receive(payload),
            Err(e) => leptos::logging::error!("событие {event}: {e}"),
        }
    });
    let target = args([("kind", "Any".into())]);
    let request = args([("event", event.into()), ("target", target), ("handler", transform_callback(callback.as_ref().unchecked_ref()))]);
    callback.forget();
    if let Err(e) = invoke("plugin:event|listen", request).await {
        leptos::logging::error!("подписка на {event}: {}", error_text(e));
    }
}
