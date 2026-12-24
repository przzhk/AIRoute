//! Размер поля в пикселях: по нему считается вся схема.

use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::Element;

#[wasm_bindgen]
extern "C" {
    // в наборе web-sys этого окна наблюдателя размеров нет
    type ResizeObserver;
    #[wasm_bindgen(constructor)]
    fn new(callback: &js_sys::Function) -> ResizeObserver;
    #[wasm_bindgen(method)]
    fn observe(this: &ResizeObserver, target: &Element);
    #[wasm_bindgen(method)]
    fn disconnect(this: &ResizeObserver);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

pub fn use_size(node: NodeRef<Div>) -> ReadSignal<Option<Size>> {
    let (size, set_size) = signal(None);
    Effect::new(move |_| {
        let Some(el) = node.get() else { return };
        let read = {
            let el = el.clone();
            move || {
                let next = Some(Size { w: el.client_width().into(), h: el.client_height().into() });
                if size.try_get_untracked().is_some_and(|now| now != next) {
                    set_size.set(next);
                }
            }
        };
        read();
        // наблюдатель зовут до отрисовки: новая раскладка встаёт в тот же кадр
        let callback = Closure::<dyn FnMut()>::new(read);
        let observer = ResizeObserver::new(callback.as_ref().unchecked_ref());
        observer.observe(&el);
        let held = StoredValue::new_local((observer, callback));
        on_cleanup(move || held.with_value(|(observer, _)| observer.disconnect()));
    });
    size
}
