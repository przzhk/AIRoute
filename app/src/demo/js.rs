//! Значения JS в том виде, в каком их отдаёт настоящая программа: как после разбора JSON.

use js_sys::{Object, Reflect};
use serde::Serialize;
use serde_wasm_bindgen::Serializer;
use wasm_bindgen::JsValue;

/// None становится null, а карты — обычными объектами.
pub fn to_js(value: &impl Serialize) -> JsValue {
    value.serialize(&Serializer::json_compatible()).unwrap_or_default()
}

pub fn set(object: &Object, name: &str, value: &JsValue) {
    // у обычного объекта запись свойства не отказывает
    let _ = Reflect::set(object, &name.into(), value);
}

pub fn get(value: &JsValue, name: &str) -> JsValue {
    Reflect::get(value, &name.into()).unwrap_or_default()
}

/// Объект с ключами в заданном порядке.
pub fn object<'a>(pairs: impl IntoIterator<Item = (&'a str, JsValue)>) -> Object {
    let object = Object::new();
    for (name, value) in pairs {
        set(&object, name, &value);
    }
    object
}
