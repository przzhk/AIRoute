//! Движение, которое запускается из кода (Web Animations API). Кривые и сроки те же, что в styles/tokens.css.

use wasm_bindgen::prelude::*;
use web_sys::{Animation, Element};

pub const EASE_OUT: &str = "cubic-bezier(.23,1,.32,1)";

/// Миллисекунды. Открытие медленнее закрытия: открытие человек разглядывает, закрытие уже решил.
pub const OPEN: f64 = 220.0;
pub const CLOSE: f64 = 160.0;
pub const PAGE: f64 = 180.0;

/// Какая доля раскрыта сейчас, если нажали посреди движения: оттуда оно и развернётся. progress — доля прошедшего пути.
pub fn revealed(opening: bool, from: f64, progress: f64) -> f64 {
    if opening {
        from + (1.0 - from) * progress
    } else {
        from * (1.0 - progress)
    }
}

/// Кадр: свойства под именами из JS (clipPath, opacity, transform, offset).
pub type Frame = Vec<(&'static str, JsValue)>;

pub struct Timing {
    /// Миллисекунды.
    pub duration: f64,
    pub easing: &'static str,
    /// Как в CSS animation-fill-mode.
    pub fill: &'static str,
}

impl Timing {
    /// Обычный ход: резкое начало, мягкий конец, после себя ничего не оставляет.
    pub fn out(duration: f64) -> Timing {
        Timing { duration, easing: EASE_OUT, fill: "none" }
    }
}

#[wasm_bindgen]
extern "C" {
    // в web-sys настройки анимации пока под web_sys_unstable_apis, хотя сам метод давно есть везде
    #[wasm_bindgen(extends = Element)]
    type Animated;
    #[wasm_bindgen(method)]
    fn animate(this: &Animated, frames: &JsValue, options: &JsValue) -> Animation;
}

fn object(pairs: impl IntoIterator<Item = (&'static str, JsValue)>) -> JsValue {
    let object = js_sys::Object::new();
    for (name, value) in pairs {
        let _ = js_sys::Reflect::set(&object, &name.into(), &value);
    }
    object.into()
}

pub fn animate(el: &Element, frames: impl IntoIterator<Item = Frame>, timing: &Timing) -> Animation {
    let frames: js_sys::Array = frames.into_iter().map(object).collect();
    let options = object([("duration", timing.duration.into()), ("easing", timing.easing.into()), ("fill", timing.fill.into())]);
    el.unchecked_ref::<Animated>().animate(&frames, &options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reversed_disclosure_starts_where_it_was_caught() {
        assert_eq!(revealed(true, 0.0, 0.25), 0.25);
        assert_eq!(revealed(false, 1.0, 0.25), 0.75);
        assert_eq!(revealed(true, 0.5, 0.5), 0.75);
        assert_eq!(revealed(false, 0.5, 1.0), 0.0);
    }
}
