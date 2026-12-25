//! Окно поверх программы. Esc, возврат фокуса и блокировку фона даёт сам <dialog>.

use super::ico::{Ico, Icon};
use super::toasts::Toasts;
use leptos::ev::MouseEvent;
use leptos::html::Dialog;
use leptos::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use wasm_bindgen::prelude::*;

/// Заголовку нужно своё имя, чтобы окно на него сослалось.
fn heading_id() -> String {
    static LAST: AtomicU32 = AtomicU32::new(0);
    format!("sheet-{}", LAST.fetch_add(1, Ordering::Relaxed))
}

#[component]
pub fn Sheet(
    #[prop(into)] open: Signal<bool>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(into)] title: Signal<String>,
    /// Лист во всю высоту у правого края: для длинного содержимого.
    #[prop(optional)]
    drawer: bool,
    children: Children,
) -> impl IntoView {
    let node = NodeRef::<Dialog>::new();
    let id = heading_id();
    let labelled_by = id.clone();
    Effect::new(move |_| {
        let open = open.get();
        let Some(dialog) = node.get() else { return };
        if open && !dialog.open() {
            let _ = dialog.show_modal();
        }
        if !open && dialog.open() {
            dialog.close();
        }
    });
    // нажатие мимо содержимого приходит самому окну
    let outside = move |ev: &MouseEvent| ev.target().map(JsValue::from) == node.get_untracked().map(JsValue::from);
    // выделяя текст, кнопку отпускают и за краем листа: это не «закрыть»
    let pressed_outside = StoredValue::new(false);
    view! {
        <dialog node_ref=node class=if drawer { "sheet drawer" } else { "sheet" } aria-labelledby=labelled_by on:close=move |_| { on_close.try_run(()); }
            on:pointerdown=move |ev| pressed_outside.set_value(outside(&ev))
            on:click=move |ev| {
                if pressed_outside.get_value() && outside(&ev) {
                    on_close.run(());
                }
            }>
            <div class="sheet-in">
                <div class="sheet-h">
                    <h2 id=id tabindex="-1" autofocus>{move || title.get()}</h2>
                    <button type="button" class="ib" aria-label="Закрыть" title="Закрыть" on:click=move |_| on_close.run(())><Ico icon=Icon::X /></button>
                </div>
                {children()}
            </div>
            // всё вне открытого окна браузер перекрывает и отключает: сообщения нужны и внутри него
            <Show when=move || open.get()>
                <Toasts />
            </Show>
        </dialog>
    }
}
