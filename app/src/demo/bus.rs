//! События: подписчики живут всё время жизни окна.

use super::js::object;
use js_sys::Function;
use std::cell::RefCell;
use wasm_bindgen::JsValue;

thread_local! {
    static LISTENERS: RefCell<Vec<(String, Function)>> = RefCell::default();
}

pub fn listen(event: String, receive: Function) {
    LISTENERS.with_borrow_mut(|all| all.push((event, receive)));
}

pub fn emit(event: &str, payload: &JsValue) {
    // список копируется: подписчик вправе подписаться ещё на что-то, пока получает событие
    let targets: Vec<Function> = LISTENERS.with_borrow(|all| all.iter().filter(|l| l.0 == event).map(|l| l.1.clone()).collect());
    let message = object([("payload", payload.clone())]);
    for target in targets {
        if let Err(e) = target.call1(&JsValue::UNDEFINED, &message) {
            leptos::logging::error!("событие {event}: {e:?}");
        }
    }
}
