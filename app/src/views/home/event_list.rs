//! События связи списком: когда и что.

use crate::store::Store;
use airoute_contract::LinkEvent;
use leptos::prelude::*;
use wasm_bindgen::JsValue;

const DAY_MS: f64 = 24.0 * 3_600_000.0;

#[component]
pub fn EventList(#[prop(into)] events: Signal<Vec<LinkEvent>>) -> impl IntoView {
    view! {
        <ul class="events">
            <For each=move || events.get() key=|e| (e.ts, e.kind as u8, e.text.clone()) let:event>
                <EventRow event=event />
            </For>
        </ul>
    }
}

#[component]
fn EventRow(event: LinkEvent) -> impl IntoView {
    let ts = event.ts as f64;
    let date = js_sys::Date::new(&JsValue::from_f64(ts));
    let moment = String::from(date.to_iso_string());
    let recent = Store::get().clock.read(move || js_sys::Date::now() - ts < DAY_MS);
    let title = event.text.clone();
    view! {
        <li>
            <time datetime=moment>{move || when(ts, recent.get())}</time>
            <span title=title>{event.text}</span>
        </li>
    }
}

/// Время события; у тех, что старше суток, вместо него дата.
fn when(ts: f64, recent: bool) -> String {
    let date = js_sys::Date::new(&JsValue::from_f64(ts));
    let text = if recent {
        date.to_locale_time_string_with_options("ru-RU", &options(&[("hour", "2-digit"), ("minute", "2-digit")]))
    } else {
        date.to_locale_date_string("ru-RU", &options(&[("day", "numeric"), ("month", "short")]))
    };
    text.into()
}

fn options(fields: &[(&str, &str)]) -> JsValue {
    let options = js_sys::Object::new();
    for (name, value) in fields {
        let _ = js_sys::Reflect::set(&options, &JsValue::from_str(name), &JsValue::from_str(value));
    }
    options.into()
}
