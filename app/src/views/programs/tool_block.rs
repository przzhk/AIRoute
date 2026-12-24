use super::block::Block;
use crate::components::button::{Button, Size};
use crate::components::progress_line::ProgressLine;
use crate::ipc::api;
use crate::kit::tools::{install_block, stage_text, tool_verdict};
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
            <p role="status">
                {move || if cancelling.get() { "Отменяем…" } else { stage_text(stage.get()) }}
                {move || percent.get().filter(|_| !cancelling.get()).map(|p| view! { <span class="num-val">{p}" %"</span> })}
            </p>
            <ProgressLine percent=percent label=format!("Установка {}", tool.name()) />
        }
        .into_any(),
        Face::Failed => view! {
            <p class="bad" role="alert">{error}</p>
            <p>
                {move || blocked.get().unwrap_or("Проверьте связь и попробуйте ещё раз.")}
                " "
                <button type="button" class="link" on:click=|_| quietly(api::open_log(), |()| {})>"Открыть журнал"</button>
            </p>
        }
        .into_any(),
        Face::Missing => view! {
            <p>"Не установлен. "{move || blocked.get().unwrap_or("AIRoute скачает его и сразу подключит к прокси.")}</p>
        }
        .into_any(),
        Face::Installed => view! {
            <p>
                <span class=move || format!("st st-{}", verdict.with(|v| v.tone.name()))>{move || verdict.with(|v| v.word)}"."</span>
                " "
                {move || verdict.with(|v| v.why.clone())}
            </p>
        }
        .into_any(),
    };

    view! { <Block title=format!("{} в терминале", tool.name()) action=action>{body}</Block> }
}
