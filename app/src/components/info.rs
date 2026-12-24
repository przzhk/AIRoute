use super::ico::{Ico, Icon};
use super::tooltip::Tooltip;
use leptos::prelude::*;

/// Пояснение за значком «i»: видно сразу по наведению, нажатию и с клавиатуры.
#[component]
pub fn Info(#[prop(into)] text: Signal<String>) -> impl IntoView {
    view! {
        <Tooltip label=text at_once=true>
            <button type="button" class="info" aria-label=move || text.get()><Ico icon=Icon::INFO /></button>
        </Tooltip>
    }
}
