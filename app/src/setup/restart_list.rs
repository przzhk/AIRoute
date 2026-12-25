use crate::components::app_icon::AppIcon;
use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::components::restart_sheet::RestartSheet;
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
    let asking = RwSignal::new(false);
    let name = app.name.clone();
    view! {
        <div class="row">
            <AppIcon id=id.as_str().to_string() icon=icon />
            <div class="who"><strong>{app.name}</strong></div>
            <Show when=move || done.get() fallback=move || view! { <Button size=Size::Small busy=busy on:click=move |_| asking.set(true)>"Перезапустить"</Button> }>
                <span class="done" role="status"><Ico icon=Icon::CHECK class="good" />"Перезапущен"</span>
            </Show>
            <RestartSheet open=asking name=name on_confirm=move |()| restarts.restart(id) />
        </div>
    }
}

#[component]
pub fn RestartList(#[prop(into)] apps: Signal<Vec<AppView>>, restarts: Restarts) -> impl IntoView {
    view! {
        <section>
            <h2>"Перезапустите открытые программы"</h2>
            <p class="muted">"Через прокси они пойдут только после этого. Сначала сохраните в них работу"</p>
        </section>
        <div class="list">
            <For each=move || apps.get() key=|a| a.id let:app>
                {restart_row(app, restarts)}
            </For>
        </div>
    }
}
