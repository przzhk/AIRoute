//! Мини-окно: та же схема в одну линию — компьютер, выключатель, флаг и слово состояния.

use crate::components::button::Button;
use crate::components::scheme::canvas::Canvas;
use crate::components::scheme::geometry::mini_layout;
use crate::components::scheme::power::use_power;
use crate::components::scheme::size::use_size;
use crate::components::scheme::words::state_word;
use crate::components::toasts::Toasts;
use crate::ipc::api;
use crate::kit::dom::follow_theme;
use crate::kit::format::country_name;
use crate::store::{quietly, St, Store};
use airoute_contract::LinkPhase;
use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlSelectElement;

/// Без сообщений программы: в маленьком окне им не место, только ошибки.
fn choose(store: Store, id: String) {
    spawn_local(async move {
        match api::set_active(id).await {
            Ok(applied) => store.app.publish(applied.state),
            Err(e) => store.toasts.error(e),
        }
    });
}

#[component]
fn Under() -> impl IntoView {
    let st = St::get();
    let latency = Store::get().latency;
    let has_proxy = st.pick(|s| s.proxies.iter().any(|p| p.active));
    // страна выхода есть, только когда прокси действительно куда-то вышел; имя прокси видно в списке ниже
    let exit = st.pick(|s| if matches!(s.link.phase, LinkPhase::Online | LinkPhase::Blocked) { country_name(&s.country) } else { String::new() });
    let online = st.pick(|s| s.link.phase == LinkPhase::Online);
    let last = Memo::new(move |_| latency.with(|points| points.last().and_then(|p| p.1)).filter(|_| online.get()));
    view! {
        <Show when=move || has_proxy.get() fallback=|| view! { <p class="mini-line">"Прокси не добавлен"</p> }>
            <p class="mini-line">
                <span class="grow">{move || exit.with(|exit| if exit.is_empty() { "Прокси".into() } else { format!("Выход: {exit}") })}</span>
                {move || last.get().map(|ms| view! { <span>{ms}" мс"</span> })}
            </p>
        </Show>
    }
}

#[component]
fn Word(copy: bool) -> impl IntoView {
    let st = St::get();
    let word = st.pick(|s| state_word(s.link.phase, &country_name(&s.country)));
    let size = move || if word.with(|w| w.encode_utf16().count()) > 14 { "18px" } else { "24px" };
    view! {
        <div class="labels" aria-hidden=copy.then_some("true")>
            <h1 class="mini-word" role=(!copy).then_some("status") style:font-size=size>{move || word.get()}</h1>
        </div>
    }
}

/// Выбор прокси, когда их несколько.
#[component]
fn Choice() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let many = st.pick(|s| s.proxies.len() > 1);
    let proxies = st.pick(|s| s.proxies.iter().map(|p| (p.id.clone(), p.name.clone())).collect::<Vec<_>>());
    let active = st.pick(|s| s.active.clone().unwrap_or_default());
    view! {
        <Show when=move || many.get()>
            <select class="input" aria-label="Активный прокси" on:change=move |ev| {
                let select = event_target::<HtmlSelectElement>(&ev);
                let chosen = select.value();
                // список показывает настоящий прокси: новый встанет, когда программа его примет
                select.set_value(&active.get_untracked());
                choose(store, chosen);
            }>
                <For each=move || proxies.get() key=|proxy| proxy.clone() let:proxy>
                    <option value=proxy.0.clone() prop:selected=move || active.with(|a| *a == proxy.0)>{proxy.1.clone()}</option>
                </For>
            </select>
        </Show>
    }
}

#[component]
fn Panel() -> impl IntoView {
    let node = NodeRef::<Div>::new();
    let size = use_size(node);
    let layout = Memo::new(move |_| size.get().map(|s| mini_layout(s.w, s.h)));
    let power = use_power();
    let stations = Memo::new(|_| vec![]);
    view! {
        <main class="mini" data-tauri-drag-region="true">
            <Canvas node=node layout=layout stations=stations on_toggle=move |()| power.toggle() small=true
                labels=|_, copy| view! { <Word copy=copy /> } />
            <Under />
            <div class="mini-foot">
                <Choice />
                <Button on:click=move |_| quietly(api::show_main(), |()| {})>"Открыть AIRoute"</Button>
            </div>
            {power.sheet()}
        </main>
    }
}

#[component]
fn Loaded() -> impl IntoView {
    Store::get().app.provide();
    view! {
        <div class="win">
            <Panel />
            <Toasts />
        </div>
    }
}

#[component]
pub fn Mini() -> impl IntoView {
    let store = Store::get();
    follow_theme(store.app.pick(|state| state.map(|s| s.theme).unwrap_or_default()));
    let loaded = store.app.loaded();
    view! { <Show when=move || loaded.get()><Loaded /></Show> }
}
