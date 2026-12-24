use leptos::prelude::*;

/// Знак программы одной линией, без плитки: для меню и полосы окна. Значок приложения остаётся в assets/logo.svg.
#[component]
pub fn Mark() -> impl IntoView {
    view! {
        <svg class="mark" viewBox="0 0 32 32" aria-hidden="true">
            <path d="M4 23h8" stroke="currentColor" />
            <path class="mark-go" d="M12 23c5 0 5-14 10-14h2" />
            <circle class="mark-go" cx="25" cy="9" r="3" />
        </svg>
    }
}
