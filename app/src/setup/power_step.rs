use super::restart_list::{use_restarts, RestartList};
use super::screen::Screen;
use super::tool_offers::ToolOffers;
use crate::components::button::{Button, Variant};
use crate::components::check_list::CheckList;
use crate::components::pref_rows::AutostartRow;
use crate::components::route::power::{use_power, PowerSwitch};
use crate::components::route::words::{explain, state_name, state_word, Facts};
use crate::components::route::{Country, Place, RouteLine};
use crate::kit::format::country_name;
use crate::kit::routing::is_routed;
use crate::store::{Checks, St};
use airoute_contract::{AppView, LinkPhase, State, Status};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Заголовок шага: до включения — что осталось, потом — слово состояния.
fn title(state: &State, checked: bool) -> String {
    match state.link.phase {
        LinkPhase::Off => "Осталось включить".into(),
        LinkPhase::Online if checked => "Всё работает".into(),
        phase => state_word(phase, &country_name(&state.country)),
    }
}

/// Что случилось и что делать; когда всё спокойно, пусто.
fn words(state: &State) -> String {
    if state.link.phase == LinkPhase::Off {
        return "Выключить можно в любой момент: прежние настройки Windows вернутся".into();
    }
    let proxy = state.proxies.iter().find(|p| p.active).map_or("", |p| p.name.as_str());
    explain(&Facts { phase: state.link.phase, reason: &state.link.reason, proxy, home: None, released: state.guard.released, protect: state.guard.protect, open: &[] })
}

#[component]
pub fn PowerStep(back: Callback<()>, fix: Callback<()>, done: Callback<()>) -> impl IntoView {
    let st = St::get();
    let checks = Checks::new();
    let restarts = use_restarts();
    let power = use_power();
    let on = st.pick(|s| s.on);
    let phase = st.pick(|s| s.link.phase);
    let autostart = st.pick(|s| s.autostart);
    let chosen = st.pick(|s| s.apps.iter().filter(|a| is_routed(s, &a.id.route())).cloned().collect::<Vec<AppView>>());
    let reopen = Memo::new(move |_| chosen.with(|apps| apps.iter().filter(|a| a.running).cloned().collect::<Vec<_>>()));
    let broken = Memo::new(move |_| {
        checks.last.with(|c| c.iter().flat_map(|c| &c.items).any(|c| (c.id == "conn" || c.id == "country") && c.status == Status::Fail))
    });
    let bad = Memo::new(move |_| {
        broken.get() || matches!(phase.get(), LinkPhase::Blocked | LinkPhase::Reconnecting | LinkPhase::Offline)
    });
    // при обрыве и стопе прежний итог проверки уже неверен: что случилось, говорит фраза
    let shown = Memo::new(move |_| checks.last.get().filter(|_| phase.get() == LinkPhase::Online).map(|c| c.items));
    let items = Signal::derive(move || shown.get().unwrap_or_default());
    let answered = Memo::new(move |_| phase.get() == LinkPhase::Online && (checks.checking.get() || shown.with(Option::is_some)));
    let restartable = Memo::new(move |_| shown.with(Option::is_some) && !broken.get() && reopen.with(|apps| !apps.is_empty()));
    let fine = Memo::new(move |_| shown.with(|c| c.as_ref().is_some_and(|c| c.iter().all(|c| c.status != Status::Fail))));
    let title = Memo::new(move |_| st.with(|s| title(s, fine.get())));
    let text = st.pick(words);

    // включили здесь, из трея или сочетанием клавиш: проверка идёт заново, а после выключения убирается
    Effect::new(move |_| {
        checks.clear();
        if on.get() {
            spawn_local(async move { drop(checks.run().await) });
        }
    });

    let hero = move || {
        view! { <header><h1 tabindex="-1" role="status">{move || title.get()}</h1></header> }
    };
    let actions = move || {
        view! {
            <Show when=move || on.get() && bad.get()>
                <Button on:click=move |_| { fix.try_run(()); }>"Изменить прокси"</Button>
            </Show>
            <Button kind="submit" variant=Signal::derive(move || if on.get() { Variant::Primary } else { Variant::Default })>
                {move || if on.get() { "Открыть AIRoute" } else { "Закончить без включения" }}
            </Button>
        }
    };

    view! {
        <Screen hero=hero actions=actions on_submit=done back=back>
            <div class="setup-route" data-state=move || state_name(phase.get(), true)>
                <div class="route tint">
                    <RouteLine phase=phase place=Place::Setup />
                    <PowerSwitch phase=phase pending=power.pending() on_toggle=move |()| power.toggle() />
                    <Country phase=phase />
                </div>
            </div>
            <Show when=move || answered.get()>
                <CheckList items=items waiting=checks.checking />
            </Show>
            <Show when=move || text.with(|t| !t.is_empty())>
                <p class:muted=move || !bad.get()>{move || text.get()}</p>
            </Show>
            <Show when=move || restartable.get()>
                <RestartList apps=reopen restarts=restarts />
            </Show>
            <Show when=move || on.get() && !bad.get()>
                <ToolOffers apps=chosen />
            </Show>
            <div class="list"><AutostartRow on=autostart /></div>
            {power.sheet()}
        </Screen>
    }
}
