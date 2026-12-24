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

/// Claude Code и Codex CLI для выбранных программ, которых ещё нет: поставить можно, пропустить тоже.
/// Пока связи нет, предлагать нечего: установка идёт через прокси.
#[component]
pub fn ToolOffers(#[prop(into)] apps: Signal<Vec<AppView>>) -> impl IntoView {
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
    let shown = Memo::new(move |_| offers.with(|offers| !offers.is_empty() && (online.get() || offers.iter().any(|o| installing(o.tool)))));
    view! {
        <Show when=move || shown.get()>
            <div class="list offers">
                <For each=move || offers.get() key=|o| o.tool let:offer>
                    <ToolBlock tool=offer.tool program=offer.program chosen=true />
                </For>
            </div>
        </Show>
    }
}
