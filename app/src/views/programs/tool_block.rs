use super::part::Part;
use crate::components::button::{Button, Size};
use crate::components::progress_line::ProgressLine;
use crate::ipc::api;
use crate::kit::tools::{install_block, stage_text, tool_verdict};
use crate::kit::verdict::Tone;
use crate::store::{quietly, Job, St, Store};
use airoute_contract::{Stage, Tool};
use leptos::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Running,
    Failed,
    Missing,
    Installed,
}

/// Claude Code или Codex CLI: подключён, надо открыть заново, не установлен, ставится или не поставился.
#[component]
pub fn ToolBlock(
    tool: Tool,
    /// Переключатель, вместе с которым инструмент подключается.
    #[prop(into)]
    program: Signal<String>,
    #[prop(into)] chosen: Signal<bool>,
) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let job = store.installs.job(tool);
    let state = st.pick(move |s| s.tools.of(tool));
    let on = st.pick(|s| s.on);
    let blocked = st.pick(|s| install_block(s.on, s.link.phase));
    let face = Memo::new(move |_| match job.with(|job| job.as_ref().map(|job| matches!(job, Job::Failed(_)))) {
        Some(true) => Face::Failed,
        Some(false) => Face::Running,
        None if state.get().installed => Face::Installed,
        None => Face::Missing,
    });
    let cancelling = Memo::new(move |_| job.with(|job| matches!(job, Some(Job::Running { cancelling: true, .. }))));
    let stage = Memo::new(move |_| match job.get() {
        Some(Job::Running { stage, .. }) => stage,
        _ => Stage::Prepare,
    });
    // доля известна только пока качаем
    let percent = Memo::new(move |_| match job.get() {
        Some(Job::Running { stage: Stage::Download, percent, .. }) => percent,
        _ => None,
    });
    let error = move || match job.get() {
        Some(Job::Failed(error)) => error,
        _ => String::new(),
    };
    let verdict = Memo::new(move |_| tool_verdict(state.get(), on.get(), chosen.get(), &program.get()));

    let label = move || match face.get() {
        Face::Running => "Отменить",
        Face::Failed => "Попробовать снова",
        Face::Missing | Face::Installed => "Установить",
    };
    let disabled = Signal::derive(move || match face.get() {
        Face::Running => cancelling.get(),
        _ => blocked.get().is_some(),
    });
    let act = move |_| match face.get_untracked() {
        Face::Running => store.installs.cancel(tool),
        _ => store.installs.install(tool, store),
    };
    // одна кнопка на все состояния: после нажатия фокус остаётся на ней
    let action = move || {
        view! {
            <Show when=move || face.get() != Face::Installed>
                <Button size=Size::Small disabled=disabled on:click=act>{label}</Button>
            </Show>
        }
    };

    let body = move || match face.get() {
        Face::Running => view! {
            <ProgressLine percent=percent label=format!("Установка {}", tool.name()) />
            <p role="status">
                {move || if cancelling.get() { "Отменяю" } else { stage_text(stage.get()) }}
                {move || percent.get().filter(|_| !cancelling.get()).map(|p| format!(": {p} %"))}
            </p>
        }
        .into_any(),
        Face::Failed => view! {
            <p class="bad" role="alert">{error}</p>
            <p>
                {move || blocked.get().map(|why| format!("{why}. "))}
                <button type="button" class="link" on:click=|_| quietly(api::open_log(), |()| {})>"Открыть журнал"</button>
            </p>
        }
        .into_any(),
        Face::Missing => view! {
            <p>{move || blocked.get().unwrap_or("Скачаю и сразу подключу к прокси")}</p>
        }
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

    view! { <Part title=tool.name() action=action>{body}</Part> }
}
