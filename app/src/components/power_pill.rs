use leptos::prelude::*;

/// Главный выключатель: плашка, в которую входит линия. Цвета берёт из переменных --pill-*,
/// поэтому на цветном поле он чернильный с бегунком цвета поля, а на тёмной панели лаймовый.
#[component]
pub fn PowerPill(
    #[prop(into)] on: Signal<bool>,
    #[prop(into)] on_toggle: Callback<()>,
    /// Что включает переключатель, для чтения с экрана. Подпись рядом пишет тот, кто его ставит.
    label: &'static str,
) -> impl IntoView {
    view! {
        <button type="button" role="switch" aria-checked=move || on.get().to_string() aria-label=label class="pill" on:click=move |_| on_toggle.run(())>
            <i></i>
        </button>
    }
}
