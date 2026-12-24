//! Защита от утечки: включена ли, кто заморожен, что недавно происходило и что можно сделать прямо сейчас.

use super::event_list::EventList;
use crate::components::button::{Button, Size, Variant};
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::kit::format::list_text;
use crate::store::{St, Store};
use airoute_contract::{LinkPhase, OptionName, State};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Сколько последних событий видно прямо в панели.
const RECENT: usize = 3;

/// Одна фраза о том, что защита делает в эту минуту.
fn guard_now(state: &State) -> String {
    let guard = &state.guard;
    if !guard.protect {
        return "Если прокси перестанет отвечать, программы смогут выйти в сеть напрямую.".into();
    }
    if !guard.frozen.is_empty() {
        let names: Vec<&str> = guard.frozen.iter().map(|f| f.name.as_str()).collect();
        return format!("Заморожены: {}. Разморозка запустит их, но сервисы ИИ останутся закрытыми.", list_text(&names));
    }
    let text = if state.link.phase == LinkPhase::Off {
        "Начнёт действовать, когда вы включите AIRoute."
    } else if guard.released {
        "Программы разморожены вами. Сервисы ИИ остаются закрытыми."
    } else if guard.freeze {
        "Пропадёт прокси — программы замрут и не выйдут в сеть с вашего адреса."
    } else {
        "Пропадёт прокси — сервисы ИИ закроются. Замораживание программ выключено."
    };
    text.into()
}

#[component]
pub fn GuardPanel() -> impl IntoView {
    let st = St::get();
    let events = Store::get().link_events.list();
    let recent = Memo::new(move |_| events.with(|events| events.iter().take(RECENT).cloned().collect::<Vec<_>>()));
    let any = Memo::new(move |_| events.with(|events| !events.is_empty()));
    let all = RwSignal::new(false);
    let protect = st.pick(|s| s.guard.protect);
    let text = st.pick(guard_now);
    view! {
        <section class="panel guard">
            <header>
                <h2>"Защита от утечки"</h2>
                <span class=move || if protect.get() { "st st-on" } else { "st st-warn" }>
                    {move || if protect.get() { "включена" } else { "выключена" }}
                </span>
                <span class="grow"></span>
                <Show when=move || any.get()>
                    <button type="button" class="link" on:click=move |_| all.set(true)>"Журнал"</button>
                </Show>
            </header>
            <p class="guard-now">{move || text.get()}</p>

            <Actions />

            <Show when=move || any.get() fallback=|| view! { <p class="guard-empty">"С запуска обрывов связи не было."</p> }>
                <EventList events=recent />
            </Show>
        </section>

        // лист снаружи панели: её правила для тесного списка сжали бы и полный журнал
        <Sheet open=all on_close=move |()| all.set(false) title="События связи">
            <div class="events-scroll">
                <EventList events=events />
            </div>
            <div class="btns end">
                <Button on:click=move |_| all.set(false)>"Закрыть"</Button>
            </div>
        </Sheet>
    }
}

/// Что можно сделать прямо сейчас. Пока делать нечего, ряда кнопок нет вовсе.
#[component]
fn Actions() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let trying = RwSignal::new(false);
    let protect = st.pick(|s| s.guard.protect);
    let frozen = st.pick(|s| !s.guard.frozen.is_empty());
    let broken = st.pick(|s| matches!(s.link.phase, LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked));
    let retry = move || {
        trying.set(true);
        spawn_local(async move {
            if let Err(e) = api::retry_link().await {
                store.toasts.error(e);
            }
            trying.try_set(false);
        });
    };
    view! {
        <Show when=move || broken.get() || !protect.get()>
            <div class="btns">
                <Show when=move || broken.get()>
                    <Button size=Size::Small busy=trying on:click=move |_| retry()>"Проверить сейчас"</Button>
                </Show>
                <Show when=move || frozen.get()>
                    <Button size=Size::Small on:click=move |_| store.start(api::release_frozen())>"Разморозить"</Button>
                </Show>
                <Show when=move || !protect.get()>
                    <Button size=Size::Small variant=Variant::Primary on:click=move |_| store.set_option(OptionName::Protect, true)>
                        "Включить защиту"
                    </Button>
                </Show>
            </div>
        </Show>
    }
}
