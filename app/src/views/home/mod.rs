//! Главная: маршрут с ответом на него, задержка и защита.

pub mod answer;
pub mod dock;
pub mod event_list;

use self::answer::Answer;
use self::dock::{GuardCard, LatencyCard};
use crate::components::route::power::{use_power, PowerSwitch};
use crate::components::route::stations::{stations, StationId};
use crate::components::route::words::{restart_line, state_word};
use crate::components::route::{Country, RouteLine, Stops};
use crate::kit::format::{country_name, format_uptime};
use crate::store::{St, Store};
use crate::views::add_proxy::{ask_to_add, FirstProxy};
use crate::windows::Tab;
use airoute_contract::{AppId, LinkPhase};
use leptos::prelude::*;
use std::cell::Cell;

/// Столько программ помещается на линии при обычной ширине.
const USUAL: usize = 4;

thread_local! {
    static WANTED: Cell<Option<StationId>> = const { Cell::new(None) };
}

/// Программа на маршруте ведёт в «Программы»: главная запоминает, какую открыть, раздел забирает при появлении.
pub fn take_wanted_app() -> Option<StationId> {
    WANTED.take()
}

#[component]
pub fn Home(go: Callback<Tab>, open_setup: Callback<()>) -> impl IntoView {
    let ready = St::get().pick(|s| s.proxies.iter().any(|p| p.active));
    view! {
        <Show when=move || ready.get() fallback=move || view! { <FirstProxy on_setup=open_setup /> }>
            <Dashboard go=go />
        </Show>
    }
}

/// Слово состояния и сколько всё работает.
#[component]
fn Head(phase: Memo<LinkPhase>) -> impl IntoView {
    let st = St::get();
    let word = st.pick(|s| state_word(s.link.phase, &country_name(&s.country)));
    let since = st.pick(|s| s.on_since);
    let uptime = Store::get().clock.read(move || {
        let on = phase.get() == LinkPhase::Online && since.get() != 0;
        on.then(|| format_uptime((js_sys::Date::now() as i64 - since.get()) / 1000))
    });
    let restart = st.pick(|s| {
        let named = |id: &AppId| s.apps.iter().find(|a| a.id == *id).map(|a| a.name.as_str());
        restart_line(&s.stale.iter().filter_map(named).collect::<Vec<_>>(), s.stale.contains(&AppId::ChatGpt))
    });
    view! {
        <div class="head">
            <h1 role="status" class:long=move || word.with(|w| w.chars().count() > 11)>{move || word.get()}</h1>
            {move || uptime.get().map(|time| view! { <p title="Без перерыва">{time}</p> })}
            {move || restart.get().map(|line| view! { <p class="warn" role="status">{line}</p> })}
        </div>
    }
}

#[component]
fn Dashboard(go: Callback<Tab>) -> impl IntoView {
    let st = St::get();
    let installed = Store::get().native.installed();
    let power = use_power();
    let phase = st.pick(|s| s.link.phase);
    let stops = Memo::new(move |_| installed.with(|i| st.with(|s| stations(s, i))));
    // линия кончается на последней выбранной программе
    let missing = Memo::new(move |_| stops.with(|all| all.len().max(USUAL) - all.iter().filter(|s| s.on).count()));
    let open_app = move |id| {
        WANTED.set(Some(id));
        go.run(Tab::Apps);
    };
    let add = Callback::new(move |()| {
        ask_to_add();
        go.run(Tab::Proxies);
    });
    view! {
        <main class="home">
            <section class="stage tint" aria-label="Состояние">
                <div class="route" class:five=move || stops.with(|all| all.len() > USUAL) style=("--missing", move || missing.get().to_string())>
                    <Head phase=phase />
                    <RouteLine phase=phase />
                    <PowerSwitch phase=phase pending=power.pending() on_toggle=move |()| power.toggle() />
                    <Country phase=phase />
                    <Stops stations=stops on_open=open_app />
                    <Answer phase=phase power=power on_add=add />
                </div>
            </section>
            <div class="dock">
                <LatencyCard phase=phase />
                <GuardCard />
            </div>
            {power.sheet()}
        </main>
    }
}
