//! Состояние «программы». Хранится обычным JS-объектом, чтобы patch мог менять любые поля, а порядок ключей
//! сохранялся; правила читают его типами договора.

use super::js::{self, object, to_js};
use super::{bus, now, scenario};
use airoute_contract::{Group, LinkPhase, State};
use js_sys::{Object, Reflect};
use std::cell::RefCell;
use std::collections::BTreeMap;
use wasm_bindgen::{JsError, JsValue};

thread_local! {
    static STATE: RefCell<Object> = RefCell::default();
}

/// Ключи в порядке списка: BTreeMap расставил бы их по алфавиту.
fn in_list_order(on: &BTreeMap<String, bool>, list: &[Group]) -> JsValue {
    object(list.iter().filter_map(|g| Some((g.id.as_str(), (*on.get(&g.id)?).into())))).into()
}

pub fn init(start: &State) {
    let state: Object = to_js(start).into();
    js::set(&state, "groupsOn", &in_list_order(&start.groups_on, &start.groups));
    js::set(&state, "presetsOn", &in_list_order(&start.presets_on, &start.presets));
    STATE.set(state);
}

pub fn current() -> JsValue {
    STATE.with_borrow(|s| s.clone().into())
}

pub fn read() -> Result<State, JsValue> {
    serde_wasm_bindgen::from_value(current()).map_err(|e| JsError::new(&format!("состояние демо: {e}")).into())
}

/// Новый объект с заменёнными полями: прежний, уже отданный окну, не меняется.
fn assign(patch: &Object) -> Object {
    STATE.with_borrow_mut(|state| {
        *state = Object::assign(&Object::assign(&Object::new(), state), patch);
        state.clone()
    })
}

/// Заменить поля и увеличить номер состояния.
pub fn next(patch: &Object) -> JsValue {
    let revision = Reflect::get(&current(), &"revision".into()).ok().and_then(|r| r.as_f64()).unwrap_or(0.0);
    let state = assign(patch);
    js::set(&state, "revision", &(revision + 1.0).into());
    state.into()
}

/// Заменить поля, не трогая номер.
pub fn replace(patch: &Object) {
    assign(patch);
}

pub fn send() {
    bus::emit("state", &current());
}

/// Всё, что меняется вместе с фазой связи.
pub fn phase_patch(phase: LinkPhase) -> Result<Object, JsValue> {
    let s = scenario::with_phase(&read()?, phase, now());
    Ok(object([
        ("on", s.on.into()),
        ("onSince", to_js(&s.on_since)),
        ("country", s.country.into()),
        ("ip", s.ip.into()),
        ("link", to_js(&s.link)),
        ("guard", to_js(&s.guard)),
    ]))
}

/// Сменить фазу и сообщить окну.
pub fn set_phase(phase: LinkPhase) -> Result<(), JsValue> {
    next(&phase_patch(phase)?);
    send();
    Ok(())
}
