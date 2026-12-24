use super::block::Block;
use crate::components::button::{Button, Size};
use crate::components::switch::Switch;
use crate::ipc::api;
use crate::store::{St, Store};
use airoute_contract::{AppId, OptionName};
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// Запущенная программа появляется в списке процессов не сразу.
const APPEARS: Duration = Duration::from_secs(5);

/// Сама программа для Windows: открыта ли, запустить или перезапустить.
#[component]
pub fn Desktop(id: AppId, running: Memo<bool>, here: Memo<bool>) -> impl IntoView {
    let store = Store::get();
    let busy = RwSignal::new(false);
    let start = move |_| {
        busy.set(true);
        let open = running.get_untracked();
        spawn_local(async move {
            let done = store
                .announce(async move {
                    if open {
                        api::restart_app(id).await
                    } else {
                        api::launch_app(id).await
                    }
                })
                .await;
            if done {
                set_timeout(move || spawn_local(store.native.refresh()), APPEARS);
            }
            busy.try_set(false);
        });
    };
    let text = move || {
        if !here.get() {
            "Не установлен на этом компьютере. Переключатель можно включить заранее."
        } else if running.get() {
            // когда программу открыли, интерфейс не знает, поэтому совет один для всех открытых
            "Открыт. После смены переключателя нужен перезапуск."
        } else {
            "Не запущен."
        }
    };
    let about = match id {
        AppId::ChatGpt => Some(" Codex находится внутри этой программы."),
        AppId::Cursor => Some(" Раньше назывался Cursor."),
        AppId::Claude | AppId::Antigravity => None,
    };
    let action = move || {
        view! {
            <Show when=move || here.get()>
                <Button size=Size::Small busy=busy on:click=start>{move || if running.get() { "Перезапустить" } else { "Запустить" }}</Button>
            </Show>
        }
    };
    view! {
        <Block title="Программа для Windows" action=action>
            <p>{text}{about}</p>
        </Block>
    }
}

/// Редактор Antigravity IDE читает прокси только из своих настроек.
#[component]
pub fn AntigravityIde() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let found = st.pick(|s| s.antigravity_installed || s.antigravity);
    let on = st.pick(|s| s.antigravity);
    let action = move || {
        view! {
            <Switch
                label="Настройки Antigravity IDE"
                on=on
                disabled=Signal::derive(move || !found.get())
                on_change=move |value| store.set_option(OptionName::Antigravity, value)
            />
        }
    };
    view! {
        <Block title="Настройки Antigravity IDE" action=action>
            <p>
                {move || if found.get() {
                    view! { "Для редактора: прокси запишется в "<code>"http.proxy"</code>", он нужен для входа и агента." }.into_any()
                } else {
                    "Редактор Antigravity IDE не найден на этом компьютере.".into_any()
                }}
            </p>
        </Block>
    }
}
