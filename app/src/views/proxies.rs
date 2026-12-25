//! «Прокси»: рабочий наверху, под ним запасные в том порядке, в котором AIRoute на них перейдёт.

use super::add_proxy::{take_ask_to_add, AddProxySheet, FirstProxy};
use super::proxy_row::{NowCard, SpareRow};
use super::reputation::ReputationSheet;
use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::components::info::Info;
use crate::components::switch::Switch;
use crate::server::ServerPending;
use crate::store::{St, Store};
use airoute_contract::OptionName;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{FocusOptions, HtmlElement};

/// Перестановка строк вынимает узлы из разметки, и кнопка под фокусом его теряет: вернуть после перерисовки.
/// Звать перед самой перерисовкой.
fn keep_focus() {
    let Some(focused) = document().active_element().and_then(|e| e.dyn_into::<HtmlElement>().ok()) else { return };
    queue_microtask(move || {
        if focused.is_connected() && document().active_element().as_deref() != Some(&focused) {
            let options = FocusOptions::new();
            options.set_prevent_scroll(true);
            let _ = focused.focus_with_options(&options);
        }
    });
}

#[component]
pub fn Proxies(open_setup: Callback<()>) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let adding = RwSignal::new(take_ask_to_add());
    let reputation = RwSignal::new(false);
    let some = st.pick(|s| !s.proxies.is_empty());
    let active = st.pick(|s| s.proxies.iter().find(|p| p.active).map(|p| p.id.clone()));
    let spares = st.pick(|s| s.proxies.iter().filter(|p| !p.active).map(|p| p.id.clone()).collect::<Vec<_>>());
    let any_spare = Memo::new(move |_| spares.with(|s| !s.is_empty()));
    let failover = st.pick(|s| s.failover);
    let waiting = Memo::new(move |_| store.pings.waiting());
    let ping_all = move |_| st.now().proxies.iter().for_each(|p| store.pings.ask(p.id.clone(), None));
    let rows = move || {
        keep_focus();
        spares.get()
    };
    view! {
        <Show when=move || some.get() fallback=move || view! { <FirstProxy on_setup=open_setup /> }>
            <main class="page">
                <h1 class="sr">"Прокси"</h1>
                <div class="tools">
                    <Button variant=Variant::Primary on:click=move |_| adding.set(true)><Ico icon=Icon::PLUS />"Добавить"</Button>
                    <Button busy=waiting on:click=ping_all><Ico icon=Icon::REFRESH />"Проверить все"</Button>
                </div>
                <ServerPending />
                {move || active.get().map(|id| view! { <NowCard id=id reputation=reputation /> })}
                <Show when=move || any_spare.get()
                    fallback=|| view! { <p class="muted">"Добавьте второй прокси: AIRoute перейдёт на него, если этот перестанет отвечать"</p> }>
                    <section class="spare" data-auto=move || failover.get().to_string() aria-label="Запасные">
                        <div class="spare-h">
                            <strong>"Переходить на запасной"</strong>
                            <Info text="Если прокси не ответит, AIRoute возьмёт следующий по порядку и пришлёт уведомление" />
                            <span class="grow"></span>
                            <Switch label="Переходить на запасной" on=failover on_change=move |v| store.set_option(OptionName::Failover, v) />
                        </div>
                        <ul class="list">
                            <For each=rows key=|id| id.clone() let:id>
                                <SpareRow id=id />
                            </For>
                        </ul>
                    </section>
                </Show>
                <AddProxySheet open=adding />
                <ReputationSheet open=reputation />
            </main>
        </Show>
    }
}
