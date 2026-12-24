//! Настройки.

pub mod guard;
pub mod updates;

use crate::components::button::{Button, Variant};
use crate::components::panel::Panel;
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
        <Panel>
            <div class="row">
                <div class="grow">
                    <span class="t">"Файл настроек"</span>
                    <label class="check">
                        <input type="checkbox" prop:checked=move || with_passwords.get()
                            on:change=move |e| with_passwords.set(event_target_checked(&e)) />
                        "Сохранить вместе с паролями (в файле они будут открытым текстом)"
                    </label>
                </div>
                <Button on:click=import_file>"Загрузить"</Button>
                <Button on:click=export_file>"Сохранить"</Button>
            </div>
        </Panel>
    }
}

#[component]
fn Maintenance(relay_port: Memo<u16>) -> impl IntoView {
    let store = Store::get();
    let turn_off = move |_| {
        spawn_local(async move {
            let question = "Выключить прокси для всех программ и вернуть прежние настройки Windows?";
            if host::ask(question.to_string()).await == Ok(true) {
                store.run(api::turn_off()).await;
            }
        });
    };
    view! {
        <Panel>
            <Row title="Журнал и файлы программы"
                desc=move || view! { "Локальный адрес: "<span class="mono">"127.0.0.1:"{move || relay_port.get()}</span> }>
                <Button on:click=move |_| quietly(api::open_log(), |_| {})>"Журнал"</Button>
                <Button on:click=move |_| quietly(api::open_dir(), |_| {})>"Папка настроек"</Button>
            </Row>
            <Row title="Вернуть Windows как было" desc="Отключит прокси у всех программ и восстановит прежние настройки">
                <Button variant=Variant::Danger on:click=turn_off>"Выключить всё"</Button>
            </Row>
        </Panel>
    }
}

#[component]
pub fn Settings(open_setup: Callback<()>) -> impl IntoView {
    let st = St::get();
    let theme = st.pick(|s| s.theme);
    let autostart = st.pick(|s| s.autostart);
    let notify = st.pick(|s| s.notify);
    let relay_port = st.pick(|s| s.relay_port);
    view! {
        <main class="page settings">
            <header class="ph"><div><h1>"Настройки"</h1></div></header>

            <h2 class="sec first">"Вид и запуск"</h2>
            <Panel>
                <ThemeRow theme=theme />
                <AutostartRow on=autostart />
                <NotifyRow on=notify />
                <Row title="Быстрая настройка" desc="Прокси, программы и включение по шагам">
                    <Button on:click=move |_| open_setup.run(())>"Пройти заново"</Button>
                </Row>
            </Panel>

            <h2 class="sec">"Защита и проверки"</h2>
            <Guard />

            <h2 class="sec">"Обновления"</h2>
            <Updates />

            <h2 class="sec">"Перенос на другой компьютер"</h2>
            <Transfer />

            <h2 class="sec">"Обслуживание"</h2>
            <Maintenance relay_port=relay_port />
        </main>
    }
}
