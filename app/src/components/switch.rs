use leptos::prelude::*;

/// Маленький переключатель для строк настроек и программ. Главный выключатель — PowerSwitch.
#[component]
pub fn Switch(
    #[prop(into)] on: Signal<bool>,
    #[prop(into)] on_change: Callback<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(into)] label: Signal<String>,
) -> impl IntoView {
    view! {
        <button type="button" role="switch" class="sw" aria-label=label aria-checked=move || on.get().to_string() disabled=disabled
            on:click=move |_| on_change.run(!on.get_untracked())></button>
    }
}
