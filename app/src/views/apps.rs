//! «Программы»: что идёт через прокси, по каждой программе и сервису, свои адреса и трафик.

use super::programs::dest_row::{DestRow, Note};
use super::programs::dests::{program_dests, service_dests, Dest};
use super::programs::program_details::{AntigravityIde, Desktop};
use super::programs::route_probe::RouteProbe;
use super::programs::tool_block::ToolBlock;
use super::sites::{Addresses, OwnAddresses, SiteTable};
use super::traffic_panel::TrafficPanel;
use crate::components::button::Button;
use crate::components::ico::{Ico, Icon};
use crate::components::panel::Panel;
use crate::components::row::Row;
use crate::components::scheme::stations::StationId;
use crate::components::switch::Switch;
use crate::kit::list_traffic::{split_addresses, split_traffic, AddressList, Traffic};
use crate::kit::routing::{is_installed, is_routed};
use crate::kit::tools::tool_of;
use crate::kit::verdict::{short_list, verdict, Facts};
use crate::store::{Job, St, Store};
use airoute_contract::{AppId, LinkPhase, OptionName, Stage, State, Tool};
use leptos::html::Main;
use leptos::prelude::*;
use std::cell::Cell;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

/// Ключ своих адресов в раскладке трафика.
const OWN: &str = "own";

/// Раскладка трафика: по спискам и то, что не попало ни в один.
type Split = (HashMap<String, Traffic>, Traffic);

thread_local!(static WANTED: Cell<Option<StationId>> = const { Cell::new(None) });

/// Станция на схеме ведёт в «Программы»: раздел заберёт это при появлении и раскроет нужную строку.
pub fn want_app(station: StationId) {
    WANTED.set(Some(station));
}

/// Одна фраза о том, что идёт через прокси, а что нет.
fn summary(st: &State, dests: &[Dest], own: bool) -> String {
    let mut names: Vec<&str> = dests.iter().filter(|d| is_routed(st, &d.option)).map(|d| d.name.as_str()).collect();
    if own {
        names.push("ваши адреса");
    }
    if names.is_empty() {
        return "Ничего не выбрано: всё идёт напрямую.".into();
    }
    let list = short_list(&names, 4);
    if !st.on {
        return format!("AIRoute выключен, всё идёт напрямую. После включения через прокси пойдут {list}.");
    }
    if st.link.phase == LinkPhase::Online {
        let rest = if st.env_vars { "Программы, которые читают HTTP_PROXY, тоже идут через прокси." } else { "Остальное идёт напрямую." };
        return format!("Через прокси: {list}. {rest}");
    }
    if st.guard.protect {
        format!("Связи с прокси сейчас нет. {list} не выйдут в сеть напрямую, пока она не вернётся.")
    } else {
        format!("Связи с прокси сейчас нет, а защита от утечки выключена. Выбрано: {list}.")
    }
}

/// Что сказать в свёрнутой строке про инструмент для терминала.
fn tool_note(tool: Tool, job: Option<Job>, installed: bool) -> Option<Note> {
    let name = tool.name();
    match job {
        Some(Job::Failed(_)) => Some(Note::Bad(format!("{name}: не установился"))),
        Some(Job::Running { stage, percent, .. }) => {
            let done = percent.filter(|_| stage == Stage::Download).map(|p| format!(" {p} %")).unwrap_or_default();
            Some(Note::Plain(format!("{name}: установка{done}")))
        }
        None => (!installed).then(|| Note::Plain(format!("{name} не установлен"))),
    }
}

/// Строка программы или сервиса: собирает всё, что про неё известно.
#[component]
fn DestEntry(first: Dest, dests: Memo<Vec<Dest>>, split: Memo<Split>, size: f64, wanted: Option<StationId>) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let option = first.option.clone();
    let key = option.to_string();
    let app = first.app.as_ref().map(|a| a.id);
    let tool = app.and_then(tool_of);

    let dest = {
        let option = option.clone();
        Memo::new(move |_| dests.with(|all| all.iter().find(|d| d.option == option).cloned()).unwrap_or_else(|| first.clone()))
    };
    let chosen = st.pick(move |s| is_routed(s, &option));
    let running = Memo::new(move |_| dest.with(|d| d.app.as_ref().is_some_and(|a| a.running)));
    let installed = store.native.installed();
    let here = Memo::new(move |_| dest.with(|d| d.app.as_ref().is_none_or(|a| installed.with(|i| is_installed(a, i)))));
    let frozen = st.pick(move |s| s.guard.frozen.iter().any(|f| Some(f.id) == app));
    let link = st.pick(|s| (s.on, s.link.phase, s.guard.protect));
    let verdict = Memo::new(move |_| {
        let (on, phase, protect) = link.get();
        verdict(Facts { on, chosen: chosen.get(), phase, frozen: frozen.get(), protect, running: running.get() })
    });

    let traffic = {
        let key = key.clone();
        Memo::new(move |_| split.with(|(by, _)| by.get(&key).cloned()))
    };
    let bytes = Memo::new(move |_| traffic.with(|t| t.as_ref().map_or(0, |t| t.bytes)));
    let hosts = Memo::new(move |_| traffic.with(|t| t.as_ref().map(|t| t.hosts.clone()).unwrap_or_default()));

    let icons = app.map(|id| (id, store.native.icons()));
    let icon = Signal::derive(move || icons.and_then(|(id, icons)| icons.with(|i| i.get(&id).cloned())));

    let note = app.map(|_| {
        let tool = tool.map(|tool| (tool, store.installs.job(tool), st.pick(move |s| s.tools.of(tool).installed)));
        Memo::new(move |_| {
            let state = if !here.get() {
                Some("не установлен")
            } else {
                running.get().then_some("открыт")
            };
            let state = state.map(|s| Note::Plain(s.into()));
            let tool = tool.and_then(|(tool, job, installed)| tool_note(tool, job.get(), installed.get()));
            state.into_iter().chain(tool).collect::<Vec<_>>()
        })
    });

    let name = Memo::new(move |_| dest.with(|d| d.name.clone()));
    let hint = Memo::new(move |_| dest.with(|d| d.hint.clone()));
    let domains = Memo::new(move |_| dest.with(|d| d.domains.clone()));

    view! {
        <DestRow
            dest=dest
            verdict=verdict
            chosen=chosen
            bytes=bytes
            icon=icon
            size=size
            note=note
            absent=Signal::derive(move || !here.get())
            open=app.is_some_and(|id| wanted == Some(StationId::App(id)))
        >
            {app.map(|id| view! { <Desktop id=id running=running here=here /> })}
            {tool.map(|tool| view! { <ToolBlock tool=tool program=name chosen=chosen /> })}
            {(app == Some(AppId::Antigravity)).then(|| view! { <AntigravityIde /> })}
            <Show when=move || app.is_none() && hint.with(|h| !h.is_empty())>
                <p class="about">{hint}</p>
            </Show>
            <Addresses domains=domains />
            <Show when=move || traffic.with(Option::is_some)>
                <SiteTable hosts=hosts />
            </Show>
        </DestRow>
    }
}

/// Шапка столбцов над строками.
fn columns(first: &'static str) -> impl IntoView {
    view! {
        <div class="dest-cols" aria-hidden="true"><span>{first}</span><span>"Трафик"</span><span>"Через прокси"</span></div>
    }
}

/// Другие способы подключения: переменные окружения для программ без автонастройки.
#[component]
fn Ways() -> impl IntoView {
    let store = Store::get();
    let env = St::get().pick(|s| s.env_vars);
    let desc = move || {
        move || {
            if env.get() {
                "Включены переменные HTTP_PROXY: через прокси идут и другие программы"
            } else {
                "Для программ, которые не видят настройку прокси Windows"
            }
        }
    };
    let details = move || {
        view! {
            <Row title="Переменные HTTP_PROXY и HTTPS_PROXY" desc="Для Antigravity 2, Ollama и других программ без автонастройки. Весь их трафик пойдёт через прокси">
                <Switch label="Переменные HTTP_PROXY и HTTPS_PROXY" on=env on_change=move |value| store.set_option(OptionName::EnvVars, value) />
            </Row>
        }
    };
    view! {
        <Panel class="ways">
            <Row title="Другие способы подключения" desc=desc() details=ViewFn::from(details) />
        </Panel>
    }
}

#[component]
pub fn Apps() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    store.reload_stats();

    // пришли по станции со схемы: её строка раскрыта и видна
    let wanted = WANTED.take();
    let page = NodeRef::<Main>::new();
    if let Some(wanted) = wanted {
        Effect::new(move |_| {
            let Some(page) = page.get() else { return };
            let target = if wanted == StationId::Rest { ".sec.services" } else { ".dest.wanted" };
            let Ok(Some(el)) = page.query_selector(target) else { return };
            let below = el.get_bounding_client_rect().top() - page.get_bounding_client_rect().top() - 48.0;
            page.set_scroll_top(page.scroll_top() + below.round() as i32);
        });
    }

    let programs = st.pick(program_dests);
    let services = st.pick(service_dests);
    let saved = st.pick(|s| s.extra_domains.clone());
    let split = Memo::new(move |_| {
        let dests = programs.get().into_iter().chain(services.get());
        let own = AddressList { key: OWN.into(), domains: saved.with(|s| split_addresses(s)) };
        let lists: Vec<_> = dests.map(|d| AddressList { key: d.option.to_string(), domains: d.domains }).chain([own]).collect();
        store.stats.with(|stats| split_traffic(stats.as_ref().map_or(&[], |s| &s.hosts), &lists))
    });
    let summary = Memo::new(move |_| {
        let dests: Vec<_> = programs.get().into_iter().chain(services.get()).collect();
        st.with(|s| summary(s, &dests, !split_addresses(&s.extra_domains).is_empty()))
    });
    let own_hosts = Memo::new(move |_| split.with(|(by, _)| by.get(OWN).map(|t| t.hosts.clone()).unwrap_or_default()));
    let rest = Memo::new(move |_| split.with(|(_, rest)| rest.hosts.clone()));

    // программу могли поставить только что
    let refresh = move |_| {
        spawn_local(async move {
            store.native.refresh().await;
            store.toasts.ok("Список программ обновлён");
        });
    };
    let rows = move |dests: Memo<Vec<Dest>>, size: f64| {
        view! {
            <For each=move || dests.get() key=|d| d.option.to_string() let:first>
                <DestEntry first=first dests=dests split=split size=size wanted=wanted />
            </For>
        }
    };

    view! {
        <main class="page" node_ref=page>
            <header class="ph">
                <div><h1>"Программы"</h1><p>{summary}</p></div>
                <Button on:click=refresh><Ico icon=Icon::REFRESH />"Обновить список"</Button>
            </header>
            <RouteProbe />

            <Panel attr:aria-label="Программы">
                {columns("Программа")}
                {rows(programs, 40.0)}
            </Panel>

            <h2 class="sec services">"Остальные сервисы"</h2>
            <Panel attr:aria-label="Остальные сервисы" class="compact">
                {columns("Сервис")}
                {rows(services, 28.0)}
            </Panel>

            <h2 class="sec">"Свои адреса"</h2>
            <OwnAddresses saved=saved hosts=own_hosts />

            <TrafficPanel rest=rest />

            <Ways />
        </main>
    }
}
