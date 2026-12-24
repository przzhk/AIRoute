//! Полоса сверху: знак, меню разделов и кнопки окна. За свободное место окно перетаскивают.

use super::section::Section;
use super::Tab;
use crate::components::ico::{Ico, Icon};
use crate::components::logo::Logo;
use crate::components::tooltip::{Side, Tooltip};
use crate::ipc::{api, host};
use crate::kit::nav_keys::nav_step;
use crate::store::quietly;
use leptos::ev::{KeyboardEvent, MouseEvent};
use leptos::html::Nav;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

#[component]
fn Item(tab: Tab, section: Section, update: Memo<Option<String>>) -> impl IntoView {
    let current = Memo::new(move |_| section.tab.get() == tab);
    // о новой версии говорит пункт настроек
    let news = Memo::new(move |_| tab == Tab::Settings && update.with(Option::is_some));
    view! {
        <Tooltip label=format!("Ctrl+{}", tab.index() + 1) side=Side::Bottom>
            <button type="button" data-section=tab.id() aria-current=move || current.get().then_some("page")
                tabindex=move || if current.get() { "0" } else { "-1" } on:click=move |e| section.go(tab, e.detail() > 0)>
                {tab.label()}
                <Show when=move || news.get()>
                    <span class="new" role="img" aria-label="Есть новая версия"></span>
                </Show>
            </button>
        </Tooltip>
    }
}

#[component]
fn Sections(section: Section, update: Memo<Option<String>>) -> impl IntoView {
    let nav = NodeRef::<Nav>::new();
    let arrows = move |e: KeyboardEvent| {
        let Some(root) = nav.get_untracked() else { return };
        let Ok(found) = root.query_selector_all("button") else { return };
        let items: Vec<HtmlElement> = (0..found.length()).filter_map(|i| found.get(i)?.dyn_into().ok()).collect();
        let target = event_target::<Element>(&e);
        let Some(at) = items.iter().position(|item| item.is_same_node(Some(&target))) else { return };
        let Some(next) = nav_step(&e.key(), at, items.len()) else { return };
        e.prevent_default();
        let _ = items[next].focus();
    };
    view! {
        <nav class="nav" node_ref=nav aria-label="Разделы" on:keydown=arrows data-tauri-drag-region="true">
            {Tab::ALL.map(|tab| view! { <Item tab=tab section=section update=update /> }).collect_view()}
        </nav>
    }
}

#[component]
pub fn Bar(
    section: Section,
    /// Меню есть; в мастере первой настройки вместо него имя программы.
    menu: Memo<bool>,
    /// Версия новой программы, если она есть.
    update: Memo<Option<String>>,
) -> impl IntoView {
    // двойное нажатие разворачивает окно, только если пришлось на саму полосу
    let maximize = move |e: MouseEvent| {
        if event_target::<Element>(&e).has_attribute("data-tauri-drag-region") {
            quietly(host::toggle_maximize(), |()| {});
        }
    };
    view! {
        <header class="bar" data-tauri-drag-region="true" on:dblclick=maximize>
            <Logo />
            <Show when=move || menu.get() fallback=|| view! { <b>"AIRoute"</b> }>
                <Sections section=section update=update />
            </Show>
            <div class="wbtns">
                <Show when=move || menu.get()>
                    <button type="button" title="Мини-окно" aria-label="Мини-окно" on:click=move |_| quietly(api::toggle_mini(), |_| {})>
                        <Ico icon=Icon::MINI />
                    </button>
                </Show>
                <button type="button" title="Свернуть" aria-label="Свернуть" on:click=move |_| quietly(host::minimize(), |()| {})><Ico icon=Icon::MINUS /></button>
                <button type="button" title="Развернуть" aria-label="Развернуть" on:click=move |_| quietly(host::toggle_maximize(), |()| {})>
                    <Ico icon=Icon::SQUARE />
                </button>
                // закрытие перехватывает программа и прячет окно в трей: так она знает, что окна не видно
                <button type="button" title="Скрыть в трей" aria-label="Скрыть в трей" on:click=move |_| quietly(host::close(), |()| {})><Ico icon=Icon::X /></button>
            </div>
        </header>
    }
}
