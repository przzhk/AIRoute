//! Настройки в две колонки: слева поведение, справа обновления, файл и обслуживание.

pub mod guard;
pub mod updates;

use crate::components::button::{Button, Size, Variant};
use crate::components::copy::CopyButton;
use crate::components::pref_rows::{AutostartRow, NotifyRow, ThemeRow};
use crate::components::row::Row;
use crate::ipc::{api, host};
use crate::store::{quietly, St, Store};
use guard::Guard;
use leptos::prelude::*;
use updates::Updates;
use wasm_bindgen_futures::spawn_local;

/// Настройки целиком в файл и обратно.
#[component]
fn Transfer() -> impl IntoView {
    let store = Store::get();
    let with_passwords = RwSignal::new(false);
    let export_file = move |_| {
        let with_passwords = with_passwords.get_untracked();
        spawn_local(async move {
            if let Ok(Some(path)) = host::save_json("airoute-settings.json").await {
                store.announce(api::export_settings(path, with_passwords)).await;
            }
        });
    };
    let import_file = move |_| {
        spawn_local(async move {
            if let Ok(Some(path)) = host::open_json().await {
                store.run(api::import_settings(path)).await;
            }
        });
    };
    view! {
        <section class="list" aria-label="Файл настроек">
            <Row title="Файл настроек">
                <Button size=Size::Small on:click=import_file>"Загрузить"</Button>
                <Button size=Size::Small on:click=export_file>"Сохранить"</Button>
            </Row>
            <label class="set check">
                <input type="checkbox" prop:checked=move || with_passwords.get() on:change=move |e| with_passwords.set(event_target_checked(&e)) />
                <span class="words">"Сохранять с паролями"<small class="warn">"В файле они будут открытым текстом"</small></span>
            </label>
        </section>
    }
}

#[component]
fn Maintenance() -> impl IntoView {
    let store = Store::get();
    let address = St::get().pick(|s| format!("127.0.0.1:{}", s.relay_port));
    let turn_off = move |_| {
        spawn_local(async move {
            let question = "Выключить прокси для всех программ и вернуть прежние настройки Windows?";
            if host::ask(question.to_string()).await == Ok(true) {
                store.run(api::turn_off()).await;
            }
        });
    };
    view! {
        <section class="list" aria-label="Обслуживание">
            <Row title="Диагностика">
                <Button size=Size::Small on:click=move |_| quietly(api::open_log(), |_| {})>"Журнал"</Button>
                <Button size=Size::Small on:click=move |_| quietly(api::open_dir(), |_| {})>"Папка"</Button>
            </Row>
            <Row title="Локальный адрес">
                <span class="mono">{move || address.get()}</span>
                <CopyButton text=address label="Копировать" />
            </Row>
            <Row title="Вернуть Windows как было" note="Прокси отключится у всех программ".to_string()>
                <Button size=Size::Small variant=Variant::Danger on:click=turn_off>"Выключить всё"</Button>
            </Row>
        </section>
    }
}

#[component]
pub fn Settings(open_setup: Callback<()>) -> impl IntoView {
    let st = St::get();
    let theme = st.pick(|s| s.theme);
    let autostart = st.pick(|s| s.autostart);
    let notify = st.pick(|s| s.notify);
    view! {
        <main class="page settings">
            <h1 class="sr">"Настройки"</h1>
            <div class="cols">
                <div>
                    <section class="list" aria-label="Вид и запуск">
                        <ThemeRow theme=theme />
                        <AutostartRow on=autostart />
                        <NotifyRow on=notify />
                        <Row title="Быстрая настройка">
                            <Button size=Size::Small on:click=move |_| open_setup.run(())>"Пройти заново"</Button>
                        </Row>
                    </section>
                    <Guard />
                </div>
                <div>
                    <Updates />
                    <Transfer />
                    <Maintenance />
                </div>
            </div>
        </main>
    }
}
