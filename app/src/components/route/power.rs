//! Главный выключатель один для главной и мини-окна. Включение сразу; выключение при открытых программах
//! сначала говорит, что они пойдут напрямую.

use super::stations::exposed;
use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::kit::format::list_text;
use crate::store::{St, Store};
use airoute_contract::{LinkPhase, OptionName, State};
use leptos::prelude::*;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

fn warning(state: &State) -> String {
    let names: Vec<&str> = exposed(state).map(|(_, name)| name).collect();
    let verb = match names.len() {
        0 => return "Программы выйдут в сеть с вашим настоящим адресом.".into(),
        1 => "открыт и сразу выйдет",
        _ => "открыты и сразу выйдут",
    };
    format!("{} {verb} в сеть с вашим настоящим адресом.", list_text(&names))
}

#[derive(Clone, Copy)]
pub struct Power {
    st: St,
    store: Store,
    asking: RwSignal<bool>,
    closing: RwSignal<bool>,
}

/// Вызывать в теле компонента; окно с вопросом (`sheet`) ставится на той же странице.
pub fn use_power() -> Power {
    Power { st: St::get(), store: Store::get(), asking: RwSignal::new(false), closing: RwSignal::new(false) }
}

impl Power {
    pub fn toggle(self) {
        let state = self.st.now();
        if state.guard.protect && exposed(&state).next().is_some() {
            self.asking.set(true);
        } else {
            self.flip();
        }
    }

    /// Передумали, пока включается: спрашивать не о чем, через прокси ещё никто не вышел.
    pub fn flip(self) {
        self.store.set_option(OptionName::TogglePower, JsValue::NULL);
    }

    fn plain(self) {
        self.asking.set(false);
        self.flip();
    }

    fn close_and_flip(self) {
        let apps = exposed(&self.st.now()).map(|(id, _)| id).collect();
        self.closing.set(true);
        spawn_local(async move {
            match api::close_apps(apps).await {
                Ok(()) => {
                    self.asking.try_set(false);
                    self.store.run(api::set_option(OptionName::TogglePower, JsValue::NULL)).await;
                }
                // не закрылись: выключать нельзя, иначе они выйдут в сеть напрямую
                Err(e) => self.store.toasts.error(e),
            }
            self.closing.try_set(false);
        });
    }

    pub fn sheet(self) -> impl IntoView {
        let text = self.st.pick(warning);
        let many = self.st.pick(|s| exposed(s).count() != 1);
        view! {
            <Sheet open=self.asking on_close=move |()| self.asking.set(false) title="Выключить AIRoute?">
                <p>{move || text.get()}</p>
                <div class="btns end">
                    <Button variant=Variant::Ghost on:click=move |_| self.asking.set(false)>"Отмена"</Button>
                    <Button on:click=move |_| self.plain()>"Выключить"</Button>
                    <Button variant=Variant::Primary busy=self.closing on:click=move |_| self.close_and_flip()>{move || if many.get() { "Закрыть их и выключить" } else { "Закрыть его и выключить" }}</Button>
                </div>
            </Sheet>
        }
    }
}

/// Сам переключатель: на бегунке компьютер, от него начинается маршрут.
#[component]
pub fn PowerSwitch(phase: Memo<LinkPhase>, #[prop(into)] on_toggle: Callback<()>) -> impl IntoView {
    let on = Memo::new(move |_| phase.get() != LinkPhase::Off);
    let waits = Memo::new(move |_| phase.get() == LinkPhase::Starting);
    view! {
        <button type="button" class="power" role="switch" aria-checked=move || on.get().to_string() aria-label="AIRoute" on:click=move |_| on_toggle.run(())>
            <i>
                {move || {
                    if waits.get() {
                        view! { <Ico icon=Icon::WAIT class="spin" /> }
                    } else {
                        view! { <Ico icon=if on.get() { Icon::COMPUTER } else { Icon::POWER } /> }
                    }
                }}
            </i>
            <b aria-hidden="true">"Включить"</b>
        </button>
    }
}
