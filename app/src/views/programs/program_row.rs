//! Строка программы: переключатель и то, что требует внимания. Остальное раскрывается под ней.

use super::dests::Dest;
use super::install_block::{InstallBlock, InstallButton};
use super::part::Part;
use crate::components::app_icon::AppIcon;
use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::components::info::Info;
use crate::components::restart_sheet::RestartSheet;
use crate::components::switch::Switch;
use crate::ipc::api;
use crate::kit::disclosure::use_disclosure;
use crate::kit::format::fmt_bytes;
use crate::kit::list_traffic::Traffic;
use crate::kit::routing::{is_installed, is_routed};
use crate::kit::tools::tool_of;
use crate::kit::verdict::{exception, past_proxy, Facts, Tone};
use crate::store::{Job, St, Store};
use crate::views::sites::{Addresses, SiteTable};
use airoute_contract::{AppId, Installable, OptionName, Stage, Tool};
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// Запущенная программа появляется в списке процессов не сразу.
const APPEARS: Duration = Duration::from_secs(5);

/// Перезапустить открытую программу или запустить закрытую.
#[component]
fn Start(id: AppId, running: Memo<bool>, name: Memo<String>) -> impl IntoView {
    let store = Store::get();
    let busy = RwSignal::new(false);
    let asking = RwSignal::new(false);
    let go = move |open: bool| {
        busy.set(true);
        spawn_local(async move {
            let done = store.announce(async move { if open { api::restart_app(id).await } else { api::launch_app(id).await } }).await;
            if done {
                store.stale.clear(id);
                set_timeout(move || spawn_local(store.native.refresh()), APPEARS);
            }
            busy.try_set(false);
        });
    };
    let start = move |_| if running.get_untracked() { asking.set(true) } else { go(false) };
    view! {
        <Button size=Size::Small busy=busy on:click=start>{move || if running.get() { "Перезапустить" } else { "Запустить" }}</Button>
        <RestartSheet open=asking name=name on_confirm=move |()| go(true) />
    }
}

/// Помощник Antigravity не читает прокси Windows: без переменных он ходит напрямую.
#[component]
fn Variables(chosen: Memo<bool>) -> impl IntoView {
    let store = Store::get();
    let without = St::get().pick(|s| s.on && !s.env_vars);
    let needed = move || chosen.get() && without.get();
    view! {
        <Show when=needed>
            <p class="why warn">
                "Помощнику нужны переменные Windows. "
                <button type="button" class="link" title="Задать HTTP_PROXY и HTTPS_PROXY: весь трафик программ, которые их читают, пойдёт через прокси"
                    on:click=move |_| store.set_option(OptionName::EnvVars, true)>"Включить"</button>
            </p>
        </Show>
    }
}

/// Установка видна и в свёрнутой строке: самой программы — без названия, инструмента для терминала — с ним.
fn job_note(tool: Option<Tool>, job: Option<Job>) -> Option<(Tone, String)> {
    let named = |own: &str, tools: &str| tool.map_or_else(|| own.to_string(), |tool| format!("{}: {tools}", tool.name()));
    Some(match job? {
        Job::Failed(_) => (Tone::Danger, named("Не установился", "не установился")),
        Job::Running { stage: Stage::Download, percent: Some(percent), .. } => (Tone::Idle, named(&format!("Скачиваю: {percent} %"), &format!("{percent} %"))),
        Job::Running { stage: Stage::Wait, .. } => (Tone::Idle, named("Ждёт очереди", "ждёт очереди")),
        Job::Running { .. } => (Tone::Idle, named("Устанавливается", "установка")),
    })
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
    // программа тоже знает, кто открыт со старыми настройками: и по тем переменам, что сделаны не здесь
    let listed = st.pick(move |s| s.restart.iter().any(|r| r == id.as_str()));
    let stale = Memo::new(move |_| listed.get() || store.stale.of(id) && running.get());
    // закрыли сами: при следующем запуске программа возьмёт новую настройку
    Effect::new(move |_| {
        if !running.get() {
            store.stale.clear(id);
        }
    });

    let link = st.pick(|s| (s.link.phase, s.guard.protect));
    let own_job = store.installs.job(id.into());
    // программу ставят по кнопке, пока её нет
    let offered = Memo::new(move |_| !here.get() || own_job.with(Option::is_some));
    let job = tool.map(|tool| (tool, store.installs.job(tool.into())));
    let why = Memo::new(move |_| {
        let (phase, protect) = link.get();
        let own = exception(Facts { chosen: chosen.get(), phase, frozen: frozen.get(), protect, here: here.get(), stale: stale.get() });
        job_note(None, own_job.get())
            .or_else(|| own.map(|(tone, word)| (tone, word.to_string())))
            .or_else(|| job.and_then(|(tool, job)| job_note(Some(tool), job.get())))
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
    let shown = RwSignal::new(open);
    let choose = move |value| {
        let (before, open) = (chosen.get_untracked(), running.get_untracked());
        let command = api::set_option(option.clone(), value);
        spawn_local(async move {
            // пометка только за прошедшей командой: при отказе программа работает по-прежнему
            if store.run(command).await.is_some() && open {
                store.stale.switched(id, before, value);
            }
        });
    };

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
    // пока установка идёт или не удалась, «Не установлен» над ней ничего не говорит
    let install_title = Signal::derive(move || match own_job.get() {
        Some(Job::Running { .. }) => "Установка".to_string(),
        Some(Job::Failed(_)) => "Не установился".to_string(),
        None => state.get(),
    });
    view! {
        <div class="disc" class:wanted=open>
            <div class="row">
                <AppIcon id=id.as_str().to_string() icon=icon live=running frozen=frozen />
                <div class="who">
                    <strong title=move || name.get()>{move || name.get()}</strong>
                    {move || why.get().map(|(tone, text)| view! { <p class=why_class(tone)>{text}</p> })}
                    {(id == AppId::Antigravity).then(|| view! { <Variables chosen=chosen /> })}
                </div>
                <Show when=move || stale.get() && running.get() && !frozen.get()><Start id=id running=running name=name /></Show>
                <Show when=move || offered.get()><InstallButton target=Installable::App(id) started=Callback::new(move |()| shown.set(true)) /></Show>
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
                        <Show when=move || offered.get() fallback=move || view! { <Part title=state action=move || view! { <Start id=id running=running name=name /> } /> }>
                            <InstallBlock target=Installable::App(id) title=install_title program=name chosen=chosen bare=true />
                        </Show>
                        {tool.map(|tool| view! { <InstallBlock target=Installable::Tool(tool) title=tool.name().to_string() program=name chosen=chosen /> })}
                        {(id == AppId::Antigravity).then(|| view! { <AntigravityIde /> })}
                        {move || past_proxy(id, chosen.get()).map(|(title, text)| view! { <Part title=title><p>{text}</p></Part> })}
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
