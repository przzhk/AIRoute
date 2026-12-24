//! Строка программы: переключатель и то, что требует внимания. Остальное раскрывается под ней.

use super::dests::Dest;
use super::part::Part;
use super::tool_block::ToolBlock;
use crate::components::app_icon::AppIcon;
use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::components::info::Info;
use crate::components::switch::Switch;
use crate::ipc::api;
use crate::kit::disclosure::use_disclosure;
use crate::kit::format::fmt_bytes;
use crate::kit::list_traffic::Traffic;
use crate::kit::routing::{is_installed, is_routed};
use crate::kit::tools::tool_of;
use crate::kit::verdict::{exception, Facts, Tone};
use crate::store::{Job, St, Store};
use crate::views::sites::{Addresses, SiteTable};
use airoute_contract::{AppId, OptionName, Stage, Tool};
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// Запущенная программа появляется в списке процессов не сразу.
const APPEARS: Duration = Duration::from_secs(5);

/// Перезапустить открытую программу или запустить закрытую.
#[component]
fn Start(id: AppId, running: Memo<bool>) -> impl IntoView {
    let store = Store::get();
    let busy = RwSignal::new(false);
    let start = move |_| {
        busy.set(true);
        let open = running.get_untracked();
        spawn_local(async move {
            let done = store.announce(async move { if open { api::restart_app(id).await } else { api::launch_app(id).await } }).await;
            if done {
                store.stale.clear(id);
                set_timeout(move || spawn_local(store.native.refresh()), APPEARS);
            }
            busy.try_set(false);
        });
    };
    view! { <Button size=Size::Small busy=busy on:click=start>{move || if running.get() { "Перезапустить" } else { "Запустить" }}</Button> }
}

/// Установка инструмента для терминала видна и в свёрнутой строке.
fn tool_note(tool: Tool, job: Option<Job>) -> Option<(Tone, String)> {
    let name = tool.name();
    match job? {
        Job::Failed(_) => Some((Tone::Danger, format!("{name}: не установился"))),
        Job::Running { stage: Stage::Download, percent: Some(percent), .. } => Some((Tone::Idle, format!("{name}: {percent} %"))),
        Job::Running { .. } => Some((Tone::Idle, format!("{name}: установка"))),
    }
}

/// Редактор Antigravity IDE читает прокси только из своих настроек.
#[component]
fn AntigravityIde() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let found = st.pick(|s| s.antigravity_installed || s.antigravity);
    let on = st.pick(|s| s.antigravity);
    let action = move || {
        view! {
            <Info text="Прокси запишется в настройку http.proxy редактора: он нужен для входа и агента" />
            <Switch label="Прокси в Antigravity IDE" on=on disabled=Signal::derive(move || !found.get())
                on_change=move |value| store.set_option(OptionName::Antigravity, value) />
        }
    };
    view! {
        <Part title="Прокси в Antigravity IDE" action=action>
            <Show when=move || !found.get()><p>"Редактор не найден на этом компьютере"</p></Show>
        </Part>
    }
}

#[component]
pub fn ProgramRow(first: Dest, id: AppId, dests: Memo<Vec<Dest>>, traffic: Memo<Option<Traffic>>, open: bool) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let option = first.option.clone();
    let tool = tool_of(id);
    let dest = {
        let option = option.clone();
        Memo::new(move |_| dests.with(|all| all.iter().find(|d| d.option == option).cloned()).unwrap_or_else(|| first.clone()))
    };
    let chosen = {
        let option = option.clone();
        st.pick(move |s| is_routed(s, &option))
    };
    let name = Memo::new(move |_| dest.with(|d| d.name.clone()));
    let running = Memo::new(move |_| dest.with(|d| d.app.as_ref().is_some_and(|a| a.running)));
    let installed = store.native.installed();
    let here = Memo::new(move |_| dest.with(|d| d.app.as_ref().is_none_or(|a| installed.with(|i| is_installed(a, i)))));
    let frozen = st.pick(move |s| s.guard.frozen.iter().any(|f| f.id == id));
    let stale = Memo::new(move |_| store.stale.of(id) && running.get());
    // закрыли сами: при следующем запуске программа возьмёт новую настройку
    Effect::new(move |_| {
        if !running.get() {
            store.stale.clear(id);
        }
    });

    let link = st.pick(|s| (s.link.phase, s.guard.protect));
    let job = tool.map(|tool| (tool, store.installs.job(tool)));
    let why = Memo::new(move |_| {
        let (phase, protect) = link.get();
        let own = exception(Facts { chosen: chosen.get(), phase, frozen: frozen.get(), protect, here: here.get(), stale: stale.get() });
        own.map(|(tone, word)| (tone, word.to_string())).or_else(|| job.and_then(|(tool, job)| tool_note(tool, job.get())))
    });
    let why_class = |tone| match tone {
        Tone::Warn => "why warn",
        Tone::Danger => "why bad",
        Tone::Good | Tone::Idle | Tone::Frost => "why muted",
    };

    let icons = store.native.icons();
    let icon = Signal::derive(move || icons.with(|i| i.get(&id).cloned()));
    let bytes = Memo::new(move |_| traffic.with(|t| t.as_ref().map_or(0, |t| t.bytes)));
    let hosts = Memo::new(move |_| traffic.with(|t| t.as_ref().map(|t| t.hosts.clone()).unwrap_or_default()));
    let any_hosts = Memo::new(move |_| hosts.with(|h| !h.is_empty()));
    let domains = Memo::new(move |_| dest.with(|d| d.domains.clone()));
    let choose = move |value| {
        if running.get_untracked() {
            store.stale.flip(id);
        }
        store.set_option(option.clone(), value);
    };

    let shown = RwSignal::new(open);
    let disclosure = use_disclosure(shown.into());
    let (node, mounted) = (disclosure.node, disclosure.mounted);
    let body = format!("more-{}", id.as_str());
    let controls = body.clone();
    let word = move || if shown.get() { "Свернуть" } else { "Подробнее" };
    let state = Signal::derive(move || {
        let text = if !here.get() {
            "Не установлен"
        } else if running.get() {
            "Программа открыта"
        } else {
            "Программа закрыта"
        };
        text.to_string()
    });
    view! {
        <div class="disc" class:wanted=open>
            <div class="row">
                <AppIcon id=id.as_str().to_string() icon=icon live=running frozen=frozen />
                <div class="who">
                    <strong title=move || name.get()>{move || name.get()}</strong>
                    {move || why.get().map(|(tone, text)| view! { <p class=why_class(tone)>{text}</p> })}
                </div>
                <Show when=move || stale.get() && !frozen.get()><Start id=id running=running /></Show>
                <span class="amt" title="Трафик с запуска AIRoute">{move || Some(bytes.get()).filter(|b| *b > 0).map(fmt_bytes)}</span>
                <Switch label=Signal::derive(move || format!("{} через прокси", name.get())) on=chosen on_change=choose />
                <button type="button" class="ib" title=word aria-label=move || format!("{}: {}", word(), name.get())
                    aria-expanded=move || shown.get().to_string() aria-controls=move || mounted.get().then(|| controls.clone())
                    on:click=move |_| shown.update(|s| *s = !*s)>
                    <Ico icon=Signal::derive(move || if shown.get() { Icon::UP } else { Icon::DOWN }) />
                </button>
            </div>
            <Show when=move || mounted.get()>
                <div class="more" id=body.clone() node_ref=node>
                    <div>
                        <Part title=state action=move || view! { <Show when=move || here.get()><Start id=id running=running /></Show> } />
                        {tool.map(|tool| view! { <ToolBlock tool=tool program=name chosen=chosen /> })}
                        {(id == AppId::Antigravity).then(|| view! { <AntigravityIde /> })}
                    </div>
                    <div class="sites-all">
                        <Show when=move || any_hosts.get()><SiteTable hosts=hosts /></Show>
                        <Addresses domains=domains />
                    </div>
                </div>
            </Show>
        </div>
    }
}
