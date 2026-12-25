use super::ico::{Ico, Icon};
use crate::store::Store;
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::{spawn_local, JsFuture};

/// Скопировать значение; на полторы секунды вместо значка галочка.
#[component]
pub fn CopyButton(#[prop(into)] text: Signal<String>, #[prop(into)] label: String) -> impl IntoView {
    let done = RwSignal::new(false);
    let toasts = Store::get().toasts;
    let copy = move |_| {
        let text = text.get_untracked();
        spawn_local(async move {
            if JsFuture::from(window().navigator().clipboard().write_text(&text)).await.is_err() {
                return toasts.error("Не удалось скопировать");
            }
            done.try_set(true);
            set_timeout(move || { done.try_set(false); }, Duration::from_millis(1500));
        });
    };
    let icon = Signal::derive(move || if done.get() { Icon::CHECK } else { Icon::COPY });
    let name = label.clone();
    view! {
        <button type="button" class="ib" title=label aria-label=move || if done.get() { "Скопировано".to_string() } else { name.clone() } on:click=copy>
            <Ico icon=icon />
        </button>
    }
}
