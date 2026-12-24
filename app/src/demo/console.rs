//! window.__demo: чтобы менять состояние на ходу из консоли или снимающего скрипта.

use super::js::{object, set};
use super::{bus, commands, scenario, state};
use airoute_contract::LinkPhase;
use js_sys::{Array, Object, Promise};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

pub fn install() {
    let demo = Object::new();
    let read = Closure::<dyn Fn() -> JsValue>::new(state::current).into_js_value();
    Object::define_property(&demo, &"state".into(), &object([("get", read), ("enumerable", true.into())]));

    let phase = Closure::<dyn Fn(JsValue) -> Result<(), JsValue>>::new(|phase: JsValue| {
        state::set_phase(serde_wasm_bindgen::from_value::<LinkPhase>(phase)?)
    });
    set(&demo, "phase", &phase.into_js_value());

    let power = Closure::<dyn Fn() -> Promise>::new(|| {
        let turned = commands::toggle_power();
        future_to_promise(async move { turned?.await.map(|()| JsValue::UNDEFINED) })
    });
    set(&demo, "power", &power.into_js_value());

    let patch = Closure::<dyn Fn(Object)>::new(|patch: Object| {
        state::next(&patch);
        state::send();
    });
    set(&demo, "patch", &patch.into_js_value());

    let emit = Closure::<dyn Fn(String, JsValue) -> Promise>::new(|event: String, payload: JsValue| {
        bus::emit(&event, &payload);
        Promise::resolve(&JsValue::UNDEFINED)
    });
    set(&demo, "emit", &emit.into_js_value());

    let apps: Array = scenario::APPS.iter().map(|app| JsValue::from(app.1)).collect();
    set(&demo, "apps", &apps);

    set(&js_sys::global(), "__demo", &demo);
}
