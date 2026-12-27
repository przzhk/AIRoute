//! Установка по кнопке: программы с окнами и Claude Code с Codex CLI. Кнопка одна на все состояния, поэтому фокус
//! после нажатия остаётся на ней; то, что происходит, видно под названием.

use super::part::Part;
use crate::components::button::{Button, Size};
use crate::components::progress_line::ProgressLine;
use crate::ipc::api;
use crate::kit::tools::{cancellable, install_block, install_label, install_name, offer_text, stage_text, tool_verdict};
use crate::kit::verdict::Tone;
use crate::store::{Job, St, Store};
use airoute_contract::{AppOffer, Installable, Stage, Way};
use leptos::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Running,
    Failed,
    Missing,
    Installed,
}

/// Всё про одну установку, что нужно кнопке и подписи под названием.
#[derive(Clone, Copy)]
struct Install {
    job: Memo<Option<Job>>,
    face: Memo<Face>,
    /// Только у программ с окнами.
    offer: Memo<Option<AppOffer>>,
    /// Почему сейчас ставить нельзя.
    blocked: Memo<Option<&'static str>>,
    stage: Memo<Stage>,
}

fn use_install(target: Installable) -> Install {
    let store = Store::get();
    let st = St::get();
    let job = store.installs.job(target);
    let (offer, here) = match target {
        Installable::App(app) => {
            let installed = store.native.installed();
            (store.installs.offer(app), Memo::new(move |_| installed.with(|i| i.get(&app) == Some(&true))))
        }
        Installable::Tool(tool) => (Memo::new(|_| None), st.pick(move |s| s.tools.of(tool).installed)),
    };
    let face = Memo::new(move |_| match job.with(|job| job.as_ref().map(|job| matches!(job, Job::Failed(_)))) {
        Some(true) => Face::Failed,
        Some(false) => Face::Running,
        None if here.get() => Face::Installed,
        None => Face::Missing,
    });
    let blocked = st.pick(|s| install_block(s.on, s.link.phase));
    let stage = Memo::new(move |_| match job.get() {
        Some(Job::Running { stage, .. }) => stage,
        _ => Stage::Prepare,
    });
    Install { job, face, offer, blocked, stage }
}

#[component]
pub fn InstallButton(
    target: Installable,
    /// Нажали «Установить»: например, раскрыть строку с ходом установки.
    #[prop(optional)]
    started: Option<Callback<()>>,
) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let Install { job, face, offer, blocked, stage } = use_install(target);
    let cancelling = Memo::new(move |_| job.with(|job| matches!(job, Some(Job::Running { cancelling: true, .. }))));
    // страница загрузки открывается и без связи
    let page = move || match target {
        Installable::App(app) if offer.with(|o| o.is_some_and(|o| o.way == Way::Page)) => Some(app),
        _ => None,
    };
    let label = move || match face.get() {
        Face::Running => "Отменить".into(),
        Face::Failed if page().is_none() => "Попробовать снова".into(),
        _ => install_label(offer.get()),
    };
    let disabled = Signal::derive(move || match face.get() {
        Face::Running => cancelling.get(),
        _ => page().is_none() && blocked.get().is_some(),
    });
    let act = move |_| match face.get_untracked() {
        Face::Running => store.installs.cancel(target),
        _ => match page() {
            Some(app) => store.press(api::open_download_page(app), |()| {}),
            None => {
                store.installs.install(target, install_name(target, &st.now()), store);
                if let Some(started) = started {
                    started.run(());
                }
            }
        },
    };
    let shown = move || match face.get() {
        Face::Installed => false,
        Face::Running => cancellable(target, stage.get()),
        Face::Missing | Face::Failed => true,
    };
    view! {
        <Show when=shown>
            <Button size=Size::Small disabled=disabled on:click=act attr:title=move || disabled.get().then(|| blocked.get()).flatten()>{label}</Button>
        </Show>
    }
}

/// Часть с названием и тем, что происходит с установкой; у уже стоящего инструмента — подключён ли он.
#[component]
pub fn InstallBlock(
    target: Installable,
    #[prop(into)] title: Signal<String>,
    /// Переключатель, вместе с которым инструмент подключается.
    #[prop(into)]
    program: Signal<String>,
    #[prop(into)] chosen: Signal<bool>,
    /// Кнопка стоит в другом месте (в строке программы).
    #[prop(optional)]
    bare: bool,
) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let Install { job, face, offer, blocked, stage } = use_install(target);
    let on = st.pick(|s| s.on);
    let tool = st.pick(move |s| match target {
        Installable::Tool(tool) => s.tools.of(tool),
        Installable::App(_) => Default::default(),
    });
    let verdict = Memo::new(move |_| tool_verdict(tool.get(), on.get(), chosen.get(), &program.get()));
    let cancelling = Memo::new(move |_| job.with(|job| matches!(job, Some(Job::Running { cancelling: true, .. }))));
    // доля известна только пока качаем
    let percent = Memo::new(move |_| match job.get() {
        Some(Job::Running { stage: Stage::Download, percent, .. }) => percent,
        _ => None,
    });
    let error = move || match job.get() {
        Some(Job::Failed(error)) => error,
        _ => String::new(),
    };
    let body = move || match face.get() {
        Face::Running => view! {
            <ProgressLine percent=percent label=Signal::derive(move || st.with(|s| format!("Установка {}", install_name(target, s)))) />
            <p role="status">
                {move || if cancelling.get() { "Отменяю" } else { stage_text(stage.get(), offer.get().map(|o| o.way)) }}
                {move || percent.get().filter(|_| !cancelling.get()).map(|p| format!(": {p} %"))}
            </p>
        }
        .into_any(),
        Face::Failed => {
            let page = match target {
                Installable::App(app) => Some(view! {
                    <button type="button" class="link" on:click=move |_| store.press(api::open_download_page(app), |()| {})>"Открыть страницу загрузки"</button>
                    " · "
                }),
                Installable::Tool(_) => None,
            };
            view! {
                <p class="bad" role="alert">{error}</p>
                <p>
                    {move || blocked.get().map(|why| format!("{why}. "))}
                    {page}
                    <button type="button" class="link" on:click=move |_| store.press(api::open_log(), |()| {})>"Открыть журнал"</button>
                </p>
                <Show when=move || offer.with(|o| o.is_some_and(|o| o.store))>
                    <p>"Microsoft Store скачивает сам, не через прокси"</p>
                </Show>
            }
            .into_any()
        }
        Face::Missing => (move || {
            let why = blocked.get().filter(|_| offer.with(|o| o.is_none_or(|o| o.way != Way::Page)));
            // у программы, которой нечего добавить к кнопке, строки нет
            Some(why.unwrap_or_else(|| offer_text(offer.get()))).filter(|text| !text.is_empty()).map(|text| view! { <p>{text}</p> })
        })
        .into_any(),
        Face::Installed => view! {
            <p class:warn=move || verdict.with(|v| v.tone == Tone::Warn)>
                {move || verdict.with(|v| match v.why.as_deref().filter(|why| !why.is_empty()) {
                    Some(why) => format!("{}. {why}", v.word),
                    None => v.word.to_string(),
                })}
            </p>
        }
        .into_any(),
    };
    let action = move || (!bare).then(|| view! { <InstallButton target=target /> });
    view! { <Part title=title action=action>{body}</Part> }
}
