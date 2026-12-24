use crate::components::app_icon::AppIcon;
use crate::components::button::Button;
use crate::components::ico::{Ico, Icon};
use crate::components::panel::Panel;
use crate::components::row::{Content, Row};
use crate::ipc::api;
use crate::store::Store;
use airoute_contract::{AppId, AppView};
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Copy, PartialEq)]
enum Restart {
    Busy,
    Done,
}

/// Перезапуски, нажатые на последнем шаге. Живут в шаге, а не в списке: список пропадает при выключении.
#[derive(Clone, Copy)]
pub struct Restarts {
    pressed: RwSignal<HashMap<AppId, Restart>>,
    store: Store,
}

/// Вызывать в теле компонента.
pub fn use_restarts() -> Restarts {
    Restarts { pressed: RwSignal::new(HashMap::new()), store: Store::get() }
}

impl Restarts {
    fn of(self, id: AppId) -> Memo<Option<Restart>> {
        Memo::new(move |_| self.pressed.with(|p| p.get(&id).copied()))
    }

    fn restart(self, id: AppId) {
        self.pressed.update(|p| {
            p.insert(id, Restart::Busy);
        });
        spawn_local(async move {
            let done = self.store.announce(api::restart_app(id)).await;
            self.pressed.try_update(|p| {
                if done {
                    p.insert(id, Restart::Done);
                } else {
                    p.remove(&id);
                }
            });
        });
    }
}

fn restart_row(app: AppView, restarts: Restarts) -> impl IntoView {
    let id = app.id;
    let icons = restarts.store.native.icons();
    let icon = Signal::derive(move || icons.with(|all| all.get(&id).cloned()));
    let state = restarts.of(id);
    let done = Memo::new(move |_| state.get() == Some(Restart::Done));
    let busy = Signal::derive(move || state.get() == Some(Restart::Busy));
    view! {
        <Row title=app.name desc=Content::when(move || done.get(), "Перезапущен")
            lead=move || view! { <AppIcon id=id.as_str().to_string() icon=icon size=32.0 /> }>
            <Show when=move || done.get() fallback=move || view! { <Button busy=busy on:click=move |_| restarts.restart(id)>"Перезапустить"</Button> }>
                <Ico icon=Icon::CHECK class="good" />
            </Show>
        </Row>
    }
}

#[component]
pub fn RestartList(#[prop(into)] apps: Signal<Vec<AppView>>, restarts: Restarts) -> impl IntoView {
    view! {
        <h2 class="sec">"Перезапустите открытые программы"</h2>
        <p class="hint under">"Они пойдут через прокси только после перезапуска. Сначала сохраните в них работу."</p>
        <Panel>
            <For each=move || apps.get() key=|a| a.id let:app>
                {restart_row(app, restarts)}
            </For>
        </Panel>
    }
}
