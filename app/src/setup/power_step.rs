use super::restart_list::{use_restarts, RestartList};
use super::screen::Screen;
use super::setup_checks::SetupChecks;
use super::tool_offers::ToolOffers;
use crate::components::button::{Button, Variant};
use crate::components::panel::Panel;
use crate::components::pref_rows::AutostartRow;
use crate::components::scheme::field::Field;
use crate::components::scheme::power::use_power;
use crate::kit::routing::is_routed;
use crate::store::{Checks, St};
use airoute_contract::{AppView, LinkPhase, Status};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Подсказка под схемой: что сделать дальше. Что происходит, говорит само поле.
fn hint(on: bool, checking: bool) -> &'static str {
    if !on {
        "Нажмите на переключатель. Выключить можно в любой момент, прежние настройки Windows вернутся."
    } else if checking {
        "Проверяю, открываются ли сайты. Обычно это занимает до 20 секунд."
    } else {
        ""
    }
}

#[component]
pub fn PowerStep(back: Callback<()>, fix: Callback<()>, choose: Callback<()>, done: Callback<()>) -> impl IntoView {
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
    // при обрыве и стопе прежний итог проверки уже неверен: что случилось, говорит поле
    let shown = Memo::new(move |_| checks.last.get().filter(|_| phase.get() == LinkPhase::Online).map(|c| c.items));
    let restartable = Memo::new(move |_| shown.with(Option::is_some) && !broken.get() && reopen.with(|apps| !apps.is_empty()));
    let next = Memo::new(move |_| hint(on.get(), checks.checking.get()));

    // включили здесь, из трея или сочетанием клавиш: проверка идёт заново, а после выключения убирается
    Effect::new(move |_| {
        checks.clear();
        if on.get() {
            spawn_local(async move { drop(checks.run().await) });
        }
    });

    let hero = move || {
        view! {
            <div class="setup-field">
                <Field on_toggle=Callback::new(move |()| power.toggle()) on_station=Callback::new(move |_| { choose.try_run(()); })
                    on_proxy=fix />
            </div>
        }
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
            <Show when=move || !next.get().is_empty()>
                <p class="hint">{move || next.get()}</p>
            </Show>
            {move || shown.get().map(|checks| view! { <SetupChecks checks=checks /> })}
            <Show when=move || restartable.get()>
                <RestartList apps=reopen restarts=restarts />
            </Show>
            <Show when=move || on.get()>
                <ToolOffers apps=chosen later="Установить можно позже в разделе «Программы»." />
            </Show>
            <Panel class="boot-row">
                <AutostartRow on=autostart />
            </Panel>
            {power.sheet()}
        </Screen>
    }
}
