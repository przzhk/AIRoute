//! «Программы»: что идёт через прокси, куда пойдёт любой адрес, свои адреса и трафик.

use super::programs::dests::{program_dests, service_dests};
use super::programs::program_row::ProgramRow;
use super::programs::route_probe::RouteProbe;
use super::programs::service_tile::ServiceTile;
use super::sites::OwnAddresses;
use super::traffic::Traffic;
use crate::components::button::Button;
use crate::components::copy::CopyButton;
use crate::components::ico::{Ico, Icon};
use crate::components::menu::Menu;
use crate::components::route::stations::StationId;
use crate::components::row::Row;
use crate::components::sheet::Sheet;
use crate::components::switch::Switch;
use crate::kit::format::fmt_bytes;
use crate::kit::list_traffic::{split_traffic, AddressList};
use crate::store::{St, Store};
use crate::views::home::take_wanted_app;
use airoute_contract::OptionName;
use leptos::html::Main;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Что открыто листом справа.
#[derive(Clone, Copy, PartialEq)]
enum Drawer {
    Own,
    Traffic,
    Env,
}

/// Переменные окружения для программ, которые не видят прокси Windows.
#[component]
fn Env() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let on = st.pick(|s| s.env_vars);
    let port = st.pick(|s| s.relay_port);
    let line = move |name: &'static str| {
        let text = Memo::new(move |_| format!("{name}=http://127.0.0.1:{}", port.get()));
        view! {
            <div class="copy-row"><span class="mono grow clip">{move || text.get()}</span><CopyButton text=text label=format!("Копировать {name}") /></div>
        }
    };
    view! {
        <p class="muted">"Для Ollama, Antigravity 2 и других программ, которые не видят прокси Windows. Весь их трафик пойдёт через прокси"</p>
        <div class="flush">
            <Row title="Задать в Windows">
                <Switch label="Задать переменные HTTP_PROXY и HTTPS_PROXY в Windows" on=on on_change=move |value| store.set_option(OptionName::EnvVars, value) />
            </Row>
        </div>
        <div class="pf">{line("HTTP_PROXY")}{line("HTTPS_PROXY")}</div>
    }
}

#[component]
pub fn Apps() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    store.reload_stats();

    // пришли по программе с маршрута: её строка раскрыта и видна
    let wanted = take_wanted_app();
    let page = NodeRef::<Main>::new();
    if let Some(wanted) = wanted {
        Effect::new(move |_| {
            let Some(page) = page.get() else { return };
            let target = if wanted == StationId::Rest { ".svcs" } else { ".wanted" };
            let Ok(Some(el)) = page.query_selector(target) else { return };
            // прокручиваем, только если строка не помещается целиком
            let below = el.get_bounding_client_rect().bottom() - page.get_bounding_client_rect().bottom() + 24.0;
            page.set_scroll_top(below.max(0.0).round() as i32);
        });
    }

    let programs = st.pick(program_dests);
    let services = st.pick(service_dests);
    let split = Memo::new(move |_| {
        let dests = programs.get().into_iter().chain(services.get());
        let lists: Vec<_> = dests.map(|d| AddressList { key: d.option.to_string(), domains: d.domains }).collect();
        store.stats.with(|stats| split_traffic(stats.as_ref().map_or(&[], |s| &s.hosts), &lists))
    });
    let total = Memo::new(move |_| store.stats.with(|s| s.as_ref().map_or(0, |s| s.total_up + s.total_down)));
    let off = st.pick(|s| !s.on);
    let saved = st.pick(|s| s.extra_domains.clone());

    let drawer = RwSignal::new(None::<Drawer>);
    let is_open = move |which| Signal::derive(move || drawer.get() == Some(which));
    let close = move |()| drawer.set(None);

    // программу могли поставить только что
    let refresh = move |_| {
        spawn_local(async move {
            store.native.refresh().await;
            store.toasts.ok("Список программ обновлён");
        });
    };

    view! {
        <main class="page" node_ref=page>
            <h1 class="sr">"Программы"</h1>
            <div class="tools">
                <RouteProbe />
                <Button on:click=move |_| drawer.set(Some(Drawer::Own))><Ico icon=Icon::LIST />"Свои адреса"</Button>
                <Button on:click=move |_| drawer.set(Some(Drawer::Traffic)) attr:title="Трафик с запуска и журнал соединений">
                    "Трафик" {move || Some(total.get()).filter(|t| *t > 0).map(|t| format!(" {}", fmt_bytes(t)))}
                </Button>
                <Menu label="Ещё" name="Ещё" class="ib" face=|| view! { <Ico icon=Icon::DOTS /> }>
                    <button type="button" role="menuitem" on:click=refresh><Ico icon=Icon::REFRESH />"Обновить список"</button>
                    <button type="button" role="menuitem" on:click=move |_| drawer.set(Some(Drawer::Env))><Ico icon=Icon::GLOBE />"Переменные HTTP_PROXY"</button>
                </Menu>
            </div>
            <Show when=move || off.get()>
                <p class="muted">"AIRoute выключен: пока всё идёт напрямую"</p>
            </Show>

            <section class="list" aria-label="Программы">
                <For each=move || programs.get() key=|d| d.id.clone() let:first>
                    {first.app.as_ref().map(|a| a.id).map(|id| {
                        let key = first.option.to_string();
                        let traffic = Memo::new(move |_| split.with(|(by, _)| by.get(&key).cloned()));
                        view! { <ProgramRow first=first.clone() id=id dests=programs traffic=traffic open=wanted == Some(StationId::App(id)) /> }
                    })}
                </For>
            </section>

            <section class="svcs" aria-label="Сервисы">
                <For each=move || services.get() key=|d| d.id.clone() let:service>
                    <ServiceTile service=service />
                </For>
            </section>

            <Sheet open=is_open(Drawer::Own) on_close=close title="Свои адреса" drawer=true>
                <Show when=move || drawer.get() == Some(Drawer::Own)><OwnAddresses saved=saved /></Show>
            </Sheet>
            <Sheet open=is_open(Drawer::Traffic) on_close=close title="Трафик с запуска" drawer=true>
                <Show when=move || drawer.get() == Some(Drawer::Traffic)><Traffic /></Show>
            </Sheet>
            <Sheet open=is_open(Drawer::Env) on_close=close title="Переменные HTTP_PROXY" drawer=true>
                <Show when=move || drawer.get() == Some(Drawer::Env)><Env /></Show>
            </Sheet>
        </main>
    }
}
