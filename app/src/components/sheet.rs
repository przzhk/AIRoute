//! Окно поверх программы. Esc, возврат фокуса и блокировку фона даёт сам <dialog>.

use leptos::html::Dialog;
use leptos::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::prelude::*;
use web_sys::Element;

#[wasm_bindgen]
extern "C" {
    // прямоугольника элемента в наборе web-sys этого окна нет
    type Placed;
    type Rect;
    #[wasm_bindgen(method, js_name = getBoundingClientRect)]
    fn rect(this: &Placed) -> Rect;
    #[wasm_bindgen(method, getter)]
    fn left(this: &Rect) -> f64;
    #[wasm_bindgen(method, getter)]
    fn top(this: &Rect) -> f64;
    #[wasm_bindgen(method, getter)]
    fn width(this: &Rect) -> f64;
    #[wasm_bindgen(method, getter)]
    fn height(this: &Rect) -> f64;
}

/// Откуда нажали: окно выезжает чуть с той стороны. Вектор от середины экрана, ужатый до нескольких пикселей.
fn origin(pressed: Option<Element>) -> (String, String) {
    let body = document().body().map(Element::from);
    let Some(el) = pressed.filter(|el| Some(el) != body.as_ref()) else { return ("0px".into(), "0px".into()) };
    let r = el.unchecked_ref::<Placed>().rect();
    let side = |size: Result<JsValue, JsValue>| size.ok().and_then(|v| v.as_f64()).unwrap_or_default();
    // половины округляются вверх, и «минус ноль» не получается
    let pull = |d: f64| format!("{}px", ((d * 0.14).clamp(-48.0, 48.0) + 0.5).floor());
    (pull(r.left() + r.width() / 2.0 - side(window().inner_width()) / 2.0), pull(r.top() + r.height() / 2.0 - side(window().inner_height()) / 2.0))
}

/// Заголовку нужно своё имя, чтобы окно на него сослалось.
fn heading_id() -> String {
    static LAST: AtomicU32 = AtomicU32::new(0);
    format!("sheet-{}", LAST.fetch_add(1, Ordering::Relaxed))
}

#[component]
pub fn Sheet(#[prop(into)] open: Signal<bool>, #[prop(into)] on_close: Callback<()>, #[prop(into)] title: Signal<String>, children: Children) -> impl IntoView {
    let node = NodeRef::<Dialog>::new();
    let id = heading_id();
    let labelled_by = id.clone();
    Effect::new(move |_| {
        let open = open.get();
        let Some(dialog) = node.get() else { return };
        if open && !dialog.open() {
            let (x, y) = origin(document().active_element());
            let style = web_sys::HtmlElement::style(&dialog);
            let _ = style.set_property("--from-x", &x);
            let _ = style.set_property("--from-y", &y);
            let _ = dialog.show_modal();
        }
        if !open && dialog.open() {
            dialog.close();
        }
    });
    view! {
        <dialog node_ref=node class="sheet" aria-labelledby=labelled_by on:close=move |_| on_close.run(())
            on:click=move |ev| {
                // нажатие мимо содержимого приходит самому окну
                let target = ev.target().map(JsValue::from);
                if target == node.get_untracked().map(JsValue::from) {
                    on_close.run(());
                }
            }>
            <div class="sheet-in"><h2 id=id>{move || title.get()}</h2>{children()}</div>
        </dialog>
    }
}
