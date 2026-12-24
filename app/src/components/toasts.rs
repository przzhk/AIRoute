//! Сообщения внизу окна. Что показать, решает хранилище (`Store::toasts`), здесь только вид и движение.

use super::ico::{Ico, Icon};
use crate::kit::leave::{enter, leave, Places};
use crate::kit::motion::Timing;
use crate::store::{Store, ToastItem, ToastKind, Toasts as Messages};
use leptos::ev;
use leptos::html::{Button, Div};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, MutationObserver, MutationObserverInit};

/// Приход и переезд соседей, мс; уход быстрее.
const COME: f64 = 300.0;
const GO: Timing = Timing { duration: 150.0, easing: "ease-out", fill: "forwards" };

/// Узлы сообщений по порядку, без уходящих копий.
fn nodes(list: &Element) -> Vec<Element> {
    let mut nodes = vec![];
    let mut next = list.first_element_child();
    while let Some(node) = next {
        next = node.next_element_sibling();
        if !node.has_attribute("inert") {
            nodes.push(node);
        }
    }
    nodes
}

/// Окно перестраивается вокруг сообщений (закрылся мастер, и они съехали ниже): тогда они переезжают плавно.
fn follow_window(list: Element, places: StoredValue<Option<Places>, LocalStorage>) {
    let remember = {
        let list = list.clone();
        move || {
            places.try_set_value(Some(Places::of(&list)));
        }
    };
    let resize = window_event_listener(ev::resize, {
        let remember = remember.clone();
        move |_| remember()
    });
    let Some(window_frame) = list.closest(".win").ok().flatten() else { return on_cleanup(move || resize.remove()) };
    let moved = Closure::<dyn FnMut()>::new(move || {
        if let Some(before) = places.try_update_value(Option::take).flatten() {
            before.slide(COME);
            request_animation_frame(remember.clone());
        }
    });
    let Ok(observer) = MutationObserver::new(moved.as_ref().unchecked_ref()) else { return };
    let options = MutationObserverInit::new();
    options.set_attributes(true);
    options.set_attribute_filter(&js_sys::Array::of1(&"data-rail".into()));
    let _ = observer.observe_with_options(&window_frame, &options);
    let held = StoredValue::new_local(Some((observer, moved)));
    on_cleanup(move || {
        resize.remove();
        if let Some((observer, _)) = held.try_update_value(Option::take).flatten() {
            observer.disconnect();
        }
    });
}

#[component]
fn Toast(toast: ToastItem, messages: Messages) -> impl IntoView {
    let ToastItem { id, text, kind } = toast;
    let node = NodeRef::<Button>::new();
    Effect::new(move |_| {
        if let Some(button) = node.get() {
            enter(&button, (0.0, 16.0), &Timing::out(COME));
        }
    });
    let (class, icon) = match kind {
        ToastKind::Ok => ("toast ok", Icon::CHECK),
        ToastKind::Err => ("toast err", Icon::ALERT),
    };
    view! {
        // transform задан, чтобы нажатие не уменьшало сообщение, как прочие кнопки
        <button type="button" node_ref=node class=class title="Скрыть" style:transform="none" on:click=move |_| messages.dismiss(id)>
            <Ico icon=icon />
            <span>{text}</span>
        </button>
    }
}

#[component]
pub fn Toasts() -> impl IntoView {
    let messages = Store::get().toasts;
    // в разметке свой список: уходящих и соседей надо застать на месте до перемены
    let shown = RwSignal::new(Vec::<ToastItem>::new());
    let list = NodeRef::<Div>::new();
    let places = StoredValue::new_local(None::<Places>);

    Effect::new(move |_| {
        let next = messages.list();
        let Some(list) = list.get() else { return };
        let before = Places::of(&list);
        shown.with_untracked(|shown| {
            for (toast, node) in shown.iter().zip(nodes(&list)) {
                if !next.iter().any(|t| t.id == toast.id) {
                    leave(&node, (0.0, 8.0), &GO);
                }
            }
        });
        shown.set(next);
        before.slide(COME);
        request_animation_frame(move || {
            places.try_set_value(Some(Places::of(&list)));
        });
    });
    Effect::new(move |_| {
        if let Some(list) = list.get() {
            follow_window((*list).clone().into(), places);
        }
    });

    view! {
        <div class="toasts" role="status" node_ref=list>
            <For each=move || shown.get() key=|t| t.id let:toast>
                <Toast toast=toast messages=messages />
            </For>
        </div>
    }
}
