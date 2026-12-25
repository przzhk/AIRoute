//! Мини-окно: тот же маршрут без программ — выключатель, линия, страна и выбор прокси.

use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::components::proxy_pick::{Face, ProxyPick};
use crate::components::route::power::{use_power, PowerSwitch};
use crate::components::route::words::{exit_label, state_name, state_word};
use crate::components::route::{use_exit, CountryNode, Place, RouteLine};
use crate::components::toasts::Toasts;
use crate::ipc::{api, host};
use crate::kit::dom::follow_theme;
use crate::kit::format::country_name;
use crate::store::{quietly, St, Store};
use crate::views::home::answer::{use_countdown, use_retry};
use airoute_contract::LinkPhase;
use leptos::prelude::*;

/// Под страной: её название и задержка, а при обрыве — сколько ждать.
#[component]
fn Under(phase: Memo<LinkPhase>) -> impl IntoView {
    let latency = Store::get().latency;
    let exit = use_exit();
    let left = use_countdown();
    let first = move || match phase.get() {
        LinkPhase::Off | LinkPhase::Starting => String::new(),
        phase => exit_label(phase, &exit.with(|c| country_name(c))),
    };
    let second = move || match phase.get() {
        LinkPhase::Online => latency.with(|points| points.last().and_then(|p| p.1)).map(|ms| format!("{ms} мс")),
        LinkPhase::Reconnecting => Some(left.get().filter(|&s| s > 0).map_or_else(|| "ищу прокси…".into(), |s| format!("ещё {s} с"))),
        _ => None,
    };
    view! { <p class="under"><span>{first}</span><span class="muted" aria-hidden="true">{second}</span></p> }
}

#[component]
fn Panel() -> impl IntoView {
    let st = St::get();
    let power = use_power();
    let phase = st.pick(|s| s.link.phase);
    let has_proxy = st.pick(|s| s.proxies.iter().any(|p| p.active));
    let word = st.pick(|s| state_word(s.link.phase, &country_name(&s.country)));
    let trouble = Memo::new(move |_| matches!(phase.get(), LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked));
    let (trying, retry) = use_retry();
    let open = move |_| quietly(api::show_main(), |()| {});
    view! {
        <main class="mini" data-state=move || state_name(phase.get(), has_proxy.get()) data-tauri-drag-region="true">
            <header data-tauri-drag-region="true">
                <h1 role="status" class:long=move || word.with(|w| w.chars().count() > 14)>{move || word.get()}</h1>
                <button type="button" title="Открыть AIRoute" aria-label="Открыть AIRoute" on:click=open><Ico icon=Icon::OPEN /></button>
                <button type="button" title="Скрыть в трей" aria-label="Скрыть в трей" on:click=move |_| quietly(host::close(), |()| {})><Ico icon=Icon::X /></button>
            </header>
            <Show when=move || has_proxy.get()
                fallback=move || view! { <p class="mini-empty">"Прокси пока нет"</p><footer><Button variant=Variant::Primary on:click=open>"Добавить прокси"</Button></footer> }>
                <div class="route tint" data-tauri-drag-region="true">
                    <RouteLine phase=phase place=Place::Mini />
                    <PowerSwitch phase=phase pending=power.pending() on_toggle=move |()| power.toggle() />
                    <div class="country"><CountryNode phase=phase /></div>
                </div>
                <Under phase=phase />
                <footer class="tint">
                    <ProxyPick face=Face::Active />
                    <Show when=move || trouble.get()>
                        <Button variant=Variant::Primary busy=trying on:click=move |_| retry()><Ico icon=Icon::REFRESH />"Проверить"</Button>
                    </Show>
                </footer>
            </Show>
            {power.sheet()}
        </main>
    }
}

#[component]
fn Loaded() -> impl IntoView {
    Store::get().app.provide();
    view! {
        <Panel />
        <Toasts />
    }
}

#[component]
pub fn Mini() -> impl IntoView {
    let store = Store::get();
    follow_theme(store.app.pick(|state| state.map(|s| s.theme).unwrap_or_default()));
    let loaded = store.app.loaded();
    view! { <Show when=move || loaded.get()><Loaded /></Show> }
}
