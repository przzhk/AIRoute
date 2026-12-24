//! Главная: схема, связь и защита.

pub mod check_result;
pub mod conn_panel;
pub mod event_list;
pub mod guard_panel;
pub mod speed;

use self::check_result::Checked;
use self::conn_panel::ConnPanel;
use self::guard_panel::GuardPanel;
use crate::components::button::{Button, Size, Variant};
use crate::components::check_list::CheckList;
use crate::components::scheme::field::Field;
use crate::components::scheme::power::use_power;
use crate::components::scheme::stations::StationId;
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::store::{St, Store};
use crate::windows::Tab;
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen_futures::spawn_local;

thread_local! {
    static WANTED: Cell<Option<StationId>> = const { Cell::new(None) };
}

/// Станция на схеме ведёт в «Программы»: главная запоминает, какую программу открыть, раздел забирает при появлении.
pub fn take_wanted_app() -> Option<StationId> {
    WANTED.take()
}

#[component]
pub fn Home(go: Callback<Tab>, open_setup: Callback<()>) -> impl IntoView {
    let ready = St::get().pick(|s| s.proxies.iter().any(|p| p.active));
    view! {
        <Show when=move || ready.get() fallback=move || view! { <Start go=go open_setup=open_setup /> }>
            <Dashboard go=go />
        </Show>
    }
}

/// Пока прокси нет, вместо схемы приглашение его добавить.
#[component]
fn Start(go: Callback<Tab>, open_setup: Callback<()>) -> impl IntoView {
    view! {
        <main class="page start">
            <h1>"Добавьте прокси, чтобы начать"</h1>
            <p>"AIRoute пустит через него Claude, ChatGPT и другие ИИ-программы. Остальные сайты и программы будут работать как раньше."</p>
            <div class="btns">
                <Button variant=Variant::Primary size=Size::Large on:click=move |_| open_setup.run(())>"Начать настройку"</Button>
                <Button size=Size::Large on:click=move |_| go.run(Tab::Proxies)>"Добавить вручную"</Button>
            </div>
        </main>
    }
}

#[component]
fn Dashboard(go: Callback<Tab>) -> impl IntoView {
    let store = Store::get();
    let power = use_power();
    let checked = RwSignal::new(None::<Checked>);
    let checking = RwSignal::new(false);
    let sheet = RwSignal::new(false);
    // проверка идёт долго: страницу могли закрыть, не дождавшись ответа
    let check = move |()| {
        checking.set(true);
        spawn_local(async move {
            match api::run_checks().await {
                Ok(items) => {
                    let answer = Checked { items, at: js_sys::Date::now() as i64 };
                    let failed = answer.problems() > 0;
                    checked.try_set(Some(answer));
                    if failed {
                        sheet.try_set(true);
                    }
                }
                Err(e) => store.toasts.error(e),
            }
            checking.try_set(false);
        });
    };
    let station = move |id| {
        WANTED.set(Some(id));
        go.run(Tab::Apps);
    };
    let answered = Memo::new(move |_| checked.with(Option::is_some));
    let items = Signal::derive(move || checked.with(|c| c.as_ref().map(|c| c.items.clone()).unwrap_or_default()));
    view! {
        <main class="page home">
            <Field on_toggle=move |()| power.toggle() on_station=station on_proxy=move |()| go.run(Tab::Proxies) />
            <div class="low">
                <ConnPanel checked=checked checking=checking on_check=check on_details=move |()| sheet.set(true) />
                <GuardPanel />
            </div>

            {power.sheet()}
            <Sheet open=sheet on_close=move |()| sheet.set(false) title="Проверка прокси">
                <Show when=move || answered.get()>
                    <CheckList items=items />
                </Show>
                <div class="btns end">
                    <Button on:click=move |_| sheet.set(false)>"Закрыть"</Button>
                </div>
            </Sheet>
        </main>
    }
}
