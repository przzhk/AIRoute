//! Полоса сверху: за неё окно перетаскивают, справа кнопки окна.

use crate::components::mark::Mark;
use crate::components::tooltip::{Side, Tooltip};
use crate::ipc::{api, host};
use crate::store::quietly;
use leptos::ev::MouseEvent;
use leptos::prelude::*;
use web_sys::Element;

#[component]
pub fn Titlebar(
    /// В мастере первой настройки меню нет: имя программы стоит здесь.
    in_setup: Memo<bool>,
) -> impl IntoView {
    // двойное нажатие разворачивает окно, только если пришлось на саму полосу
    let maximize = move |e: MouseEvent| {
        if event_target::<Element>(&e).has_attribute("data-tauri-drag-region") {
            quietly(host::toggle_maximize(), |()| {});
        }
    };
    view! {
        <header class="strip" data-tauri-drag-region="true" on:dblclick=maximize>
            <Show when=move || in_setup.get()>
                <div class="brand" data-tauri-drag-region="true"><Mark />"AIRoute"</div>
            </Show>
            <div class="winbtns">
                <Show when=move || !in_setup.get()>
                    <Tooltip label="Мини-окно" side=Side::Bottom>
                        <button type="button" class="mini-btn" aria-label="Мини-окно" on:click=move |_| quietly(api::toggle_mini(), |_| {})>
                            <svg viewBox="0 0 16 16">
                                <rect x="2" y="3" width="12" height="10" rx="2" />
                                <rect x="8" y="8" width="4.5" height="3.5" rx=".8" fill="currentColor" stroke="none" />
                            </svg>
                        </button>
                    </Tooltip>
                </Show>
                <button type="button" title="Свернуть" aria-label="Свернуть" on:click=move |_| quietly(host::minimize(), |()| {})>
                    <svg viewBox="0 0 12 12"><path d="M1 6h10" /></svg>
                </button>
                <button type="button" title="Развернуть" aria-label="Развернуть" on:click=move |_| quietly(host::toggle_maximize(), |()| {})>
                    <svg viewBox="0 0 12 12"><rect x="1.5" y="1.5" width="9" height="9" rx="1.5" /></svg>
                </button>
                // закрытие перехватывает программа и прячет окно в трей: так она знает, что окна не видно
                <button type="button" class="x" title="Скрыть в трей" aria-label="Скрыть в трей" on:click=move |_| quietly(host::close(), |()| {})>
                    <svg viewBox="0 0 12 12"><path d="m1.5 1.5 9 9M10.5 1.5l-9 9" /></svg>
                </button>
            </div>
        </header>
    }
}
