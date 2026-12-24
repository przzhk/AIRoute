use crate::kit::dom::follow_theme;
use crate::store::Store;
use leptos::prelude::*;

/// Мини-окно: та же схема в одну линию — компьютер, выключатель, флаг и слово состояния.
#[component]
pub fn Mini() -> impl IntoView {
    let store = Store::get();
    follow_theme(store.app.pick(|state| state.map(|s| s.theme).unwrap_or_default()));
    view! { <Show when=move || store.app.loaded().get()><div class="win"></div></Show> }
}
