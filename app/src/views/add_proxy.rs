//! Новый прокси: лист на странице «Прокси» и приглашение на пустой главной.

use crate::components::button::{Button, Variant};
use crate::components::proxy_draft::{use_proxy_draft, ProxyDraft};
use crate::components::proxy_fields::{OtherWay, ProxyFields};
use crate::components::seg::Seg;
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::store::Store;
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

#[component]
fn AddForm(open: RwSignal<bool>) -> impl IntoView {
    let draft = use_proxy_draft();
    let name = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let add = submit(draft, name, busy, move || {
        open.try_set(false);
    });
    view! {
        <form class="pf" on:submit=add>
            <Seg label="Способ" value=draft.manual options=[(false, "Строкой"), (true, "По полям")] on_change=move |m| draft.manual.set(m) />
            <ProxyFields draft=draft auto_focus=true />
            <label class="lbl">
                "Название, если нужно"
                <span class="field">
                    <input prop:value=move || name.get() on:input=move |e| name.set(event_target_value(&e)) placeholder="Например, Германия" />
                </span>
            </label>
            <div class="btns end">
                <Button variant=Variant::Ghost on:click=move |_| open.set(false)>"Отмена"</Button>
                <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !draft.ok.get())>"Проверить и добавить"</Button>
            </div>
        </form>
    }
}

#[component]
pub fn AddProxySheet(open: RwSignal<bool>) -> impl IntoView {
    view! {
        <Sheet open=open on_close=move |()| open.set(false) title="Новый прокси">
            // форма строится заново при каждом открытии: старый ввод не всплывает
            <Show when=move || open.get()>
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
    view! {
        <main class="empty">
            <h1>"Добавьте прокси"</h1>
            <p>"Через него пойдут Claude, ChatGPT и другие ИИ-программы. Остальное будет работать как раньше"</p>
            <form on:submit=add>
                <ProxyFields draft=draft />
                <div class="btns">
                    <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !draft.ok.get())>"Проверить и добавить"</Button>
                    <OtherWay draft=draft />
                    <Button variant=Variant::Ghost on:click=move |_| on_setup.run(())>"Быстрая настройка"</Button>
                </div>
            </form>
        </main>
    }
}
