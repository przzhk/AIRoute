use crate::kit::routing::is_installed;
use crate::kit::tools::{install_name, tool_of};
use crate::store::{St, Store};
use crate::views::programs::install_block::InstallBlock;
use airoute_contract::{AppView, Installable, LinkPhase};
use leptos::prelude::*;

/// То, что можно поставить вместе с выбранной программой.
#[derive(Clone, PartialEq)]
struct Offer {
    target: Installable,
    title: String,
    program: String,
}

/// Выбранные программы, которых нет на компьютере, и Claude Code с Codex CLI для них: поставить можно, пропустить
/// тоже. Пока связи нет, предлагать нечего: установка идёт через прокси.
#[component]
pub fn ToolOffers(#[prop(into)] apps: Signal<Vec<AppView>>) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let installed = store.native.installed();
    let offers = Memo::new(move |_| {
        let mut offers = Vec::new();
        for app in apps.get() {
            let program = app.name.clone();
            let missing = !installed.with(|i| is_installed(&app, i));
            if missing || store.installs.pending(app.id.into()) {
                offers.push(Offer { target: app.id.into(), title: program.clone(), program: program.clone() });
            }
            if let Some(tool) = tool_of(app.id) {
                if !st.with(|s| s.tools.of(tool).installed) || store.installs.pending(tool.into()) {
                    let title = st.with(|s| install_name(tool.into(), s));
                    offers.push(Offer { target: tool.into(), title, program });
                }
            }
        }
        offers
    });
    let online = st.pick(|s| s.link.phase == LinkPhase::Online);
    let shown = Memo::new(move |_| offers.with(|offers| !offers.is_empty() && (online.get() || offers.iter().any(|o| store.installs.pending(o.target)))));
    view! {
        <Show when=move || shown.get()>
            <div class="list offers">
                <For each=move || offers.get() key=|o| o.target let:offer>
                    <InstallBlock target=offer.target title=offer.title program=offer.program chosen=true />
                </For>
            </div>
        </Show>
    }
}
