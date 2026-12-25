//! Новый прокси: лист на странице «Прокси» и приглашение на пустой главной.

use crate::components::button::{Button, Variant};
use crate::components::proxy_draft::{use_proxy_draft, ProxyDraft};
use crate::components::proxy_fields::{OtherWay, ProxyFields};
use crate::components::seg::Seg;
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::server::{self, ServerActions, ServerBody, ServerPending};
use crate::store::{Screen, Store};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen_futures::spawn_local;

thread_local! {
    static ASKED: Cell<bool> = const { Cell::new(false) };
}

/// «Добавить прокси» в меню главной ведёт в «Прокси» с уже открытым листом.
pub fn ask_to_add() {
    ASKED.set(true);
}

pub fn take_ask_to_add() -> bool {
    ASKED.take()
}

/// Отправка формы: добавить, а потом сразу проверить, отвечает ли он.
fn submit(draft: ProxyDraft, name: RwSignal<String>, busy: RwSignal<bool>, on_done: impl Fn() + Copy + 'static) -> impl Fn(SubmitEvent) + Copy {
    let store = Store::get();
    move |e: SubmitEvent| {
        e.prevent_default();
        if !draft.ok.get_untracked() || busy.get_untracked() {
            return;
        }
        busy.set(true);
        let (raw, name) = (draft.raw.get_untracked(), name.get_untracked());
        spawn_local(async move {
            if let Some(applied) = store.run(api::add_proxy(raw, name)).await {
                store.toasts.ok("Прокси добавлен");
                if let Some(added) = applied.state.proxies.last() {
                    store.pings.ask(added.id.clone(), Some(store.toasts));
                }
                on_done();
            }
            busy.try_set(false);
        });
    }
}

/// Как заводят прокси в листе.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Line,
    Fields,
    Server,
}

#[component]
fn AddForm(open: RwSignal<bool>) -> impl IntoView {
    let draft = use_proxy_draft();
    let name = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let add = submit(draft, name, busy, move || {
        open.try_set(false);
    });
    let setup = Store::get().server;
    // лист открыли ради сервера: настройка идёт, её позвали кнопкой или просят убрать прокси
    let picked = RwSignal::new(untrack(|| setup.pending()) || setup.shown.get_untracked());
    let login = Memo::new(move |_| setup.screen.with(|s| *s == Screen::Login));
    let removing = Memo::new(move |_| setup.removal.with(Option::is_some));
    let own = Memo::new(move |_| picked.get() || removing.get() || !login.get());
    let way = Memo::new(move |_| match () {
        () if own.get() => Way::Server,
        () if draft.manual.get() => Way::Fields,
        () => Way::Line,
    });
    let choose = move |way: Way| {
        picked.set(way == Way::Server);
        if way != Way::Server {
            draft.manual.set(way == Way::Fields);
        }
    };
    let send = move |e: SubmitEvent| {
        if own.get_untracked() {
            e.prevent_default();
            server::submit(setup);
        } else {
            add(e);
        }
    };
    let cancel = move || open.set(false);
    let proxy = move || {
        view! {
            <ProxyFields draft=draft auto_focus=true />
            <label class="lbl">
                "Название, если нужно"
                <span class="field">
                    <input prop:value=move || name.get() on:input=move |e| name.set(event_target_value(&e)) placeholder="Например, Германия" />
                </span>
            </label>
            <div class="btns end">
                <Button variant=Variant::Ghost on:click=move |_| cancel()>"Отмена"</Button>
                <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !draft.ok.get())>"Проверить и добавить"</Button>
            </div>
        }
    };
    view! {
        <form class="pf" on:submit=send>
            <Show when=move || !own.get() || (login.get() && !removing.get())>
                <Seg label="Способ" value=way options=[(Way::Line, "Строкой"), (Way::Fields, "По полям"), (Way::Server, "Свой сервер")] on_change=choose />
            </Show>
            <Show when=move || own.get() fallback=proxy>
                // после неудачи пояснение уже прочитано, а место нужно ошибке
                {move || {
                    let lead = server::text(setup);
                    (!lead.is_empty() && setup.error.with(Option::is_none)).then(|| view! { <p class="muted">{lead}</p> })
                }}
                <ServerBody />
                <div class="btns end srv-actions">
                    <ServerActions on_close=move |()| {
                        setup.dismiss();
                        cancel();
                    } />
                </div>
            </Show>
        </form>
    }
}

#[component]
pub fn AddProxySheet(open: RwSignal<bool>) -> impl IntoView {
    let setup = Store::get().server;
    let visible = Memo::new(move |_| open.get() || setup.shown.get());
    let title = Signal::derive(move || {
        let login = setup.screen.with(|s| *s == Screen::Login) && setup.removal.with(Option::is_none);
        if login { "Новый прокси" } else { server::title(setup) }.to_string()
    });
    let close = move |()| {
        open.set(false);
        setup.dismiss();
    };
    // настройка сервера кончилась: лист больше не нужен
    Effect::new(move |seen: Option<u32>| {
        let finished = setup.finished.get();
        if seen.is_some_and(|seen| seen != finished) {
            open.set(false);
        }
        finished
    });
    view! {
        <Sheet open=visible on_close=close title=title>
            // форма строится заново при каждом открытии: старый ввод не всплывает
            <Show when=move || visible.get()>
                <AddForm open=open />
            </Show>
        </Sheet>
    }
}

/// Прокси ещё нет: одно поле, с которого всё начинается.
#[component]
pub fn FirstProxy(
    /// Открыть мастер.
    #[prop(into)]
    on_setup: Callback<()>,
) -> impl IntoView {
    let draft = use_proxy_draft();
    let name = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let add = submit(draft, name, busy, || {});
    let setup = Store::get().server;
    let adding = RwSignal::new(false);
    view! {
        <main class="empty">
            <h1>"Добавьте прокси"</h1>
            <p>"Через него пойдут Claude, ChatGPT и другие ИИ-программы. Остальное будет работать как раньше"</p>
            <form on:submit=add>
                <ProxyFields draft=draft />
                <div class="btns">
                    <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !draft.ok.get())>"Проверить и добавить"</Button>
                    <OtherWay draft=draft />
                    <Button on:click=move |_| setup.shown.set(true)>"Настроить свой сервер"</Button>
                    <Button variant=Variant::Ghost on:click=move |_| on_setup.run(())>"Быстрая настройка"</Button>
                </div>
            </form>
            <ServerPending />
            <AddProxySheet open=adding />
        </main>
    }
}
