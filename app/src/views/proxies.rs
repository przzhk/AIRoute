use crate::components::button::Button;
use crate::components::ico::{Ico, Icon};
use crate::components::panel::Panel;
use crate::components::row::Row;
use crate::components::switch::Switch;
use crate::ipc::api;
use crate::kit::dom::reduced_motion;
use crate::store::{St, Store};
use crate::views::add_proxy_form::AddProxyForm;
use crate::views::proxy_row::{Ping, ProxyRow};
use airoute_contract::OptionName;
use leptos::html::Div;
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{FocusOptions, HtmlElement, ScrollBehavior, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Что значит список из стольких прокси.
fn intro(count: usize, failover: bool) -> &'static str {
    match count {
        0 => "Добавьте первый: вставьте строку из письма или личного кабинета, где вы взяли прокси, или ссылку vless://.",
        1 => "Программы идут через этот прокси. Добавьте второй, чтобы было куда перейти, если он замолчит.",
        _ if failover => "Работает отмеченный. Если он перестанет отвечать, AIRoute попробует остальные по номерам.",
        _ => "Работает только отмеченный: переход на запасные выключен.",
    }
}

fn focus_in_place(element: &HtmlElement) {
    let options = FocusOptions::new();
    options.set_prevent_scroll(true);
    let _ = element.focus_with_options(&options);
}

/// Перестановка строк вынимает узлы из разметки, и кнопка под фокусом его теряет: вернуть после перерисовки.
/// Звать перед самой перерисовкой.
fn keep_focus() {
    let Some(focused) = document().active_element().and_then(|e| e.dyn_into::<HtmlElement>().ok()) else { return };
    queue_microtask(move || {
        if focused.is_connected() && document().active_element().as_deref() != Some(&focused) {
            focus_in_place(&focused);
        }
    });
}

/// Прокрутить к форме добавления и поставить курсор в её первое поле.
fn go_to_form(form: &HtmlElement) {
    let scroll = ScrollIntoViewOptions::new();
    scroll.set_block(ScrollLogicalPosition::End);
    scroll.set_behavior(if reduced_motion() { ScrollBehavior::Auto } else { ScrollBehavior::Smooth });
    form.scroll_into_view_with_scroll_into_view_options(&scroll);
    if let Some(input) = form.query_selector("input").ok().flatten().and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        focus_in_place(&input);
    }
}

#[component]
pub fn Proxies() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let pings = RwSignal::new(HashMap::<String, Ping>::new());
    let form = NodeRef::<Div>::new();
    let ids = st.pick(|s| s.proxies.iter().map(|p| p.id.clone()).collect::<Vec<_>>());
    let count = Memo::new(move |_| ids.with(Vec::len));
    let some = Memo::new(move |_| count.get() > 0);
    let failover = st.pick(|s| s.failover);

    let ping = move |id: String| {
        pings.update(|p| {
            p.insert(id.clone(), Ping::Busy);
        });
        spawn_local(async move {
            let result = api::ping(id.clone()).await.map(Ping::Ms).unwrap_or_else(|error| {
                store.toasts.error(error);
                Ping::Dead
            });
            pings.try_update(|p| p.insert(id, result));
        });
    };
    let ping_all = move |_| ids.get_untracked().into_iter().for_each(ping);
    let to_form = move |_| {
        if let Some(form) = form.get_untracked() {
            go_to_form(&form);
        }
    };
    let rows = move || {
        keep_focus();
        ids.get()
    };
    // курсор в строку сразу, только пока добавлять больше нечего
    let first = count.get_untracked() == 0;

    view! {
        <main class="page">
            <header class="ph">
                <div>
                    <h1>"Прокси"</h1>
                    <p>{move || intro(count.get(), failover.get())}</p>
                </div>
                <Show when=move || some.get()>
                    <div class="ph-btns">
                        <Show when=move || { count.get() > 4 }>
                            <Button on:click=to_form><Ico icon=Icon::PLUS />"Добавить"</Button>
                        </Show>
                        <Button on:click=ping_all><Ico icon=Icon::REFRESH />"Проверить все"</Button>
                    </div>
                </Show>
            </header>

            <Show when=move || some.get()>
                <Panel attr:aria-label="Ваши прокси по порядку">
                    <ol class=move || if failover.get() { "chain" } else { "chain solo" }>
                        <For each=rows key=|id| id.clone() let:id>
                            {
                                let own = id.clone();
                                let measured = Memo::new(move |_| pings.with(|p| p.get(&own).copied()));
                                let own = id.clone();
                                view! { <ProxyRow id=id ping=measured on_ping=Callback::new(move |()| ping(own.clone())) /> }
                            }
                        </For>
                    </ol>
                    <Row title="Переходить на запасной" desc="Если прокси не отвечает, AIRoute возьмёт следующий и пришлёт уведомление">
                        <Switch label="Переходить на запасной прокси" on=failover on_change=move |v| store.set_option(OptionName::Failover, v) />
                    </Row>
                </Panel>
            </Show>

            <Show when=move || some.get()>
                <h2 class="sec">"Добавить прокси"</h2>
            </Show>
            <div node_ref=form>
                <AddProxyForm auto_focus=first />
            </div>
        </main>
    }
}
