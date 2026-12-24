use crate::components::panel::Panel;
use crate::kit::format::list_text;
use crate::kit::tools::tool_of;
use crate::store::{St, Store};
use crate::views::programs::tool_block::ToolBlock;
use airoute_contract::{AppView, LinkPhase, Tool};
use leptos::prelude::*;

/// Программа, которой можно поставить инструмент для терминала.
#[derive(Clone, PartialEq)]
struct Offer {
    tool: Tool,
    program: String,
}

#[derive(Clone, PartialEq)]
enum Face {
    Nothing,
    /// Связи нет, и ничего не ставится: одна строка с названиями.
    Later(Vec<&'static str>),
    Blocks,
}

/// Claude Code и Codex CLI для выбранных программ, которых ещё нет: поставить можно, пропустить тоже.
/// Пока связи нет, одна строка о том, что это можно сделать позже.
#[component]
pub fn ToolOffers(#[prop(into)] apps: Signal<Vec<AppView>>, later: &'static str) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let claude = store.installs.job(Tool::ClaudeCode);
    let codex = store.installs.job(Tool::CodexCli);
    let installing = move |tool| match tool {
        Tool::ClaudeCode => claude.with(Option::is_some),
        Tool::CodexCli => codex.with(Option::is_some),
    };
    let tools = st.pick(|s| s.tools);
    let offers = Memo::new(move |_| {
        apps.with(|apps| {
            let offer = |app: &AppView| {
                let tool = tool_of(app.id)?;
                (!tools.get().of(tool).installed || installing(tool)).then(|| Offer { tool, program: app.name.clone() })
            };
            apps.iter().filter_map(offer).collect::<Vec<_>>()
        })
    });
    let online = st.pick(|s| s.link.phase == LinkPhase::Online);
    let face = Memo::new(move |_| {
        offers.with(|offers| {
            if offers.is_empty() {
                Face::Nothing
            } else if !online.get() && !offers.iter().any(|o| installing(o.tool)) {
                Face::Later(offers.iter().map(|o| o.tool.name()).collect())
            } else {
                Face::Blocks
            }
        })
    });

    move || match face.get() {
        Face::Nothing => ().into_any(),
        Face::Later(names) => {
            let verb = if names.len() > 1 { "не установлены" } else { "не установлен" };
            view! { <p class="hint offers-later">{format!("Для терминала: {} {verb}. {later}", list_text(&names))}</p> }.into_any()
        }
        Face::Blocks => view! {
            <Panel pad=true class="offers">
                <For each=move || offers.get() key=|o| o.tool let:offer>
                    <ToolBlock tool=offer.tool program=offer.program chosen=true />
                </For>
            </Panel>
        }
        .into_any(),
    }
}
