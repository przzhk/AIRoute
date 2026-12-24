use super::screen::{heading, Screen};
use super::tool_offers::ToolOffers;
use crate::components::app_icon::AppIcon;
use crate::components::button::{Button, Variant};
use crate::components::panel::Panel;
use crate::ipc::api;
use crate::kit::routing::{is_installed, is_routed, other_services};
use crate::store::{St, Store};
use airoute_contract::{AppId, AppView, OptionName, State};
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

/// Отметки второго шага: что предлагает программа и что человек изменил (`touched`, по имени настройки).
fn choices(state: &State, installed: &HashMap<AppId, bool>, touched: &HashMap<String, bool>) -> Vec<(OptionName, bool)> {
    // При первой настройке отмечаем то, что есть на компьютере. Дальше показываем сохранённый выбор.
    let suggest = !state.setup_done && !installed.is_empty() && state.apps.iter().any(|a| is_installed(a, installed));
    let apps = state.apps.iter().map(|app| {
        let key = app.id.route();
        let on = if suggest { is_installed(app, installed) } else { is_routed(state, &key) };
        (key, on)
    });
    let services = other_services(state).map(|(key, _)| {
        let on = is_routed(state, &key);
        (key, on)
    });
    apps.chain(services)
        .map(|(key, on)| {
            let on = touched.get(&key.to_string()).copied().unwrap_or(on);
            (key, on)
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Choice {
    options: Memo<Vec<(OptionName, bool)>>,
    touched: RwSignal<HashMap<String, bool>>,
}

impl Choice {
    fn picked(self, key: &OptionName) -> Memo<bool> {
        let key = key.clone();
        Memo::new(move |_| self.options.with(|o| o.iter().any(|(k, on)| *k == key && *on)))
    }

    fn flip(self, key: &OptionName, on: bool) {
        self.touched.update(|touched| {
            touched.insert(key.to_string(), !on);
        });
    }
}

#[component]
fn AppRow(id: AppId, choice: Choice, installed: Signal<HashMap<AppId, bool>>) -> impl IntoView {
    let st = St::get();
    let icons = Store::get().native.icons();
    let app = st.pick(move |s| s.apps.iter().find(|a| a.id == id).cloned());
    let name = move || app.with(|a| a.as_ref().map(|a| a.name.clone()));
    let here = Memo::new(move |_| installed.with(|all| app.with(|a| a.as_ref().is_some_and(|a| is_installed(a, all)))));
    let known = Memo::new(move |_| installed.with(|all| !all.is_empty()));
    let key = StoredValue::new(id.route());
    let on = choice.picked(&id.route());
    let icon = Signal::derive(move || icons.with(|all| all.get(&id).cloned()));
    view! {
        <label class="row pick">
            <AppIcon id=id.as_str().to_string() icon=icon size=32.0 />
            <span class="grow">
                <span class="t">{name}</span>
                <Show when=move || known.get()>
                    <span class="d">{move || if here.get() { "Есть на этом компьютере" } else { "Не установлен. Можно отметить заранее" }}</span>
                </Show>
            </span>
            <input type="checkbox" prop:checked=move || on.get() on:change=move |_| key.with_value(|key| choice.flip(key, on.get_untracked())) />
        </label>
    }
}

/// «Ещё сервисы»: кнопки-отметки.
#[component]
fn Services(choice: Choice) -> impl IntoView {
    let st = St::get();
    let services = st.pick(|s| other_services(s).map(|(key, group)| (key, group.clone())).collect::<Vec<_>>());
    view! {
        <div class="chips">
            <For each=move || services.get() key=|(key, _)| key.to_string() let:service>
                {
                    let (key, group) = service;
                    let on = choice.picked(&key);
                    view! {
                        <button type="button" class="pchip" aria-pressed=move || on.get().to_string() title=group.domains.join(", ")
                            on:click=move |_| choice.flip(&key, on.get_untracked())>
                            <AppIcon id=group.id size=20.0 />
                            {group.name}
                        </button>
                    }
                }
            </For>
        </div>
    }
}

#[component]
pub fn AppsStep(next: Callback<()>, back: Callback<()>) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let installed = store.native.installed();
    let touched = RwSignal::new(HashMap::new());
    let options = Memo::new(move |_| st.with(|s| installed.with(|i| touched.with(|t| choices(s, i, t)))));
    let choice = Choice { options, touched };
    let any = Memo::new(move |_| options.with(|o| o.iter().any(|(_, on)| *on)));
    let ids = st.pick(|s| s.apps.iter().map(|a| a.id).collect::<Vec<_>>());
    let chosen = Memo::new(move |_| {
        st.with(|s| options.with(|o| s.apps.iter().filter(|a| o.iter().any(|(k, on)| *on && *k == a.id.route())).cloned().collect::<Vec<AppView>>()))
    });
    let busy = RwSignal::new(false);

    let submit = move |()| {
        if busy.get_untracked() || !any.get_untracked() {
            return;
        }
        busy.set(true);
        let wanted = options.get_untracked();
        spawn_local(async move {
            let saved = async {
                for (key, on) in wanted {
                    if on != is_routed(&st.now(), &key) {
                        store.app.publish(api::set_option(key, on).await?.state);
                    }
                }
                Ok::<_, String>(())
            };
            match saved.await {
                Ok(()) => {
                    next.try_run(());
                }
                Err(e) => store.toasts.error(e),
            }
            busy.try_set(false);
        });
    };
    let hero = || heading("Что пустить через прокси", "Отмеченные программы и их сайты в браузере пойдут через прокси. Всё остальное не изменится.");
    let actions = move || {
        view! {
            <Show when=move || !any.get()>
                <span class="hint">"Отметьте хотя бы одну программу"</span>
            </Show>
            <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !any.get())>"Продолжить"</Button>
        }
    };

    view! {
        <Screen hero=hero actions=actions on_submit=submit back=back>
            <Panel>
                <For each=move || ids.get() key=|id| *id let:id>
                    <AppRow id=id choice=choice installed=installed />
                </For>
            </Panel>
            <ToolOffers apps=chosen later="Установить можно на следующем шаге, когда заработает связь." />
            <h2 class="sec">"Ещё сервисы"</h2>
            <Services choice=choice />
        </Screen>
    }
}
