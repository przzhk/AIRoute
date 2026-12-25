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
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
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

/// Растёт с каждым «передумал»: закрытие программ, начатое раньше, ничего уже не выключает. Счётчик живёт и после смены
/// раздела, иначе «Отмена» забылась бы вместе со страницей.
#[derive(Clone, Copy)]
struct Attempt(StoredValue<Arc<AtomicU32>>);

impl Attempt {
    fn new() -> Attempt {
        Attempt(StoredValue::new(Arc::default()))
    }

    fn cancel(self) {
        self.0.with_value(|n| n.fetch_add(1, Ordering::Relaxed));
    }

    /// Ответит, не передумали ли с этого момента.
    fn begin(self) -> impl Fn() -> bool {
        let count = self.0.get_value();
        let mine = count.load(Ordering::Relaxed);
        move || count.load(Ordering::Relaxed) == mine
    }
}

#[derive(Clone, Copy)]
pub struct Power {
    st: St,
    store: Store,
    asking: RwSignal<bool>,
    closing: RwSignal<bool>,
    /// Команда переключателя ещё не ответила: новое нажатие не на что опереть.
    pending: RwSignal<bool>,
    attempt: Attempt,
}

/// Вызывать в теле компонента; окно с вопросом (`sheet`) ставится на той же странице.
pub fn use_power() -> Power {
    Power {
        st: St::get(),
        store: Store::get(),
        asking: RwSignal::new(false),
        closing: RwSignal::new(false),
        pending: RwSignal::new(false),
        attempt: Attempt::new(),
    }
}

impl Power {
    pub fn toggle(self) {
        if self.pending.get_untracked() {
            return;
        }
        let state = self.st.now();
        if state.guard.protect && exposed(&state).next().is_some() {
            self.asking.set(true);
        } else {
            self.flip();
        }
    }

    /// Передумали, пока включается: спрашивать не о чем, через прокси ещё никто не вышел.
    pub fn flip(self) {
        self.switch(self.st.now().link.phase == LinkPhase::Off);
    }

    /// Команде передаётся, чего хотят, а не «наоборот»: повтор ничего не отменяет.
    fn switch(self, on: bool) {
        // страницу могли уже сменить, пока закрывались программы: команда всё равно уходит
        self.pending.try_set(true);
        spawn_local(async move {
            self.store.run(api::set_option(OptionName::TogglePower, on)).await;
            self.pending.try_set(false);
        });
    }

    fn plain(self) {
        self.asking.set(false);
        self.switch(false);
    }

    /// «Отмена», Esc, крестик и нажатие мимо листа.
    fn cancel(self) {
        self.asking.set(false);
        self.attempt.cancel();
    }

    fn close_and_flip(self) {
        let apps = exposed(&self.st.now()).map(|(id, _)| id).collect();
        let wanted = self.attempt.begin();
        self.closing.set(true);
        spawn_local(async move {
            match api::close_apps(apps).await {
                Ok(()) => {
                    if wanted() {
                        self.asking.try_set(false);
                        self.switch(false);
                    }
                }
                // не закрылись: выключать нельзя, иначе они выйдут в сеть напрямую
                Err(e) => self.store.toasts.error(e),
            }
            self.closing.try_set(false);
        });
    }

    pub fn pending(self) -> RwSignal<bool> {
        self.pending
    }

    pub fn sheet(self) -> impl IntoView {
        let text = self.st.pick(warning);
        let many = self.st.pick(|s| exposed(s).count() != 1);
        view! {
            <Sheet open=self.asking on_close=move |()| self.cancel() title="Выключить AIRoute?">
                <p>{move || text.get()}</p>
                <div class="btns end">
                    <Button variant=Variant::Ghost on:click=move |_| self.cancel()>"Отмена"</Button>
                    <Button disabled=self.closing on:click=move |_| self.plain()>"Выключить"</Button>
                    <Button variant=Variant::Primary busy=self.closing on:click=move |_| self.close_and_flip()>{move || if many.get() { "Закрыть их и выключить" } else { "Закрыть его и выключить" }}</Button>
                </div>
            </Sheet>
        }
    }
}

/// Сам переключатель: на бегунке компьютер, от него начинается маршрут.
#[component]
pub fn PowerSwitch(phase: Memo<LinkPhase>, #[prop(into)] pending: Signal<bool>, #[prop(into)] on_toggle: Callback<()>) -> impl IntoView {
    let on = Memo::new(move |_| phase.get() != LinkPhase::Off);
    let waits = Memo::new(move |_| phase.get() == LinkPhase::Starting);
    view! {
        <button type="button" class="power" role="switch" aria-checked=move || on.get().to_string() aria-label="AIRoute"
            aria-disabled=move || pending.get().then_some("true") on:click=move |_| on_toggle.run(())>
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: «Отмена», затем другой раздел, пока программы закрываются, — и защита всё равно выключалась.
    #[test]
    fn a_cancel_survives_leaving_the_page() {
        let page = Owner::new();
        let attempt = page.with(Attempt::new);
        let (cancelled, later) = (attempt.begin(), {
            attempt.cancel();
            attempt.begin()
        });
        page.cleanup();
        assert!(!cancelled());
        assert!(later(), "ушли со страницы, не передумав: выключить просили");
    }
}
