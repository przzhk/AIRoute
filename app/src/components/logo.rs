use leptos::prelude::*;

/// Знак программы, как в assets/logo.svg.
#[component]
pub fn Logo() -> impl IntoView {
    view! {
        <svg class="logo" viewBox="0 0 512 512" aria-hidden="true">
            <defs>
                <linearGradient id="logo-bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#2a1f55" /><stop offset="1" stop-color="#0b0c14" /></linearGradient>
                <linearGradient id="logo-line" x1="0" y1="1" x2="1" y2="0"><stop offset="0" stop-color="#1fe0ff" /><stop offset="1" stop-color="#c8ff3d" /></linearGradient>
            </defs>
            <rect x="8" y="8" width="496" height="496" rx="110" fill="url(#logo-bg)" />
            <path d="M80 370 H226" stroke="#fff" stroke-width="72" stroke-linecap="round" fill="none" />
            <path d="M226 370 C292,370 290,150 356,150 H392" stroke="url(#logo-line)" stroke-width="72" stroke-linecap="round" fill="none" />
            <circle cx="400" cy="150" r="58" fill="#c8ff3d" />
        </svg>
    }
}
