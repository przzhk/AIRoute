//! Связь: страна, адрес, задержка с графиком, проверка и скорость. Замеры перерисовывают только эту панель.

use super::check_result::{CheckResult, Checked};
use super::speed::{use_speed, Speed};
use crate::components::button::{Button, Size};
use crate::components::latency_chart::LatencyChart;
use crate::components::uptime::Uptime;
use crate::kit::format::{country_name, fmt_speed, quality};
use crate::kit::latency::visible_latency;
use crate::store::{St, Store};
use airoute_contract::{LatencyPoint, LinkPhase, State};
use leptos::prelude::*;

/// Что сказать вместо числа, пока пользоваться связью нельзя.
fn no_link(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Online => "",
        LinkPhase::Off => "Выключено",
        LinkPhase::Starting | LinkPhase::Checking => "Проверяю",
        LinkPhase::Reconnecting | LinkPhase::Offline => "Нет связи",
        LinkPhase::Blocked => "Сервисы закрыты",
    }
}

/// Страна выхода есть, только когда прокси действительно куда-то вышел.
fn has_exit(phase: LinkPhase) -> bool {
    matches!(phase, LinkPhase::Online | LinkPhase::Blocked)
}

/// Подпись под заголовком и подсказка к ней: та же строка с протоколом.
fn exit_line(state: &State) -> (String, String) {
    let Some(proxy) = state.proxies.iter().find(|p| p.active) else { return Default::default() };
    let country = if has_exit(state.link.phase) { country_name(&state.country) } else { String::new() };
    let exit = if country.is_empty() {
        format!("Прокси «{}»", proxy.name)
    } else {
        format!("Выход: {country} · прокси «{}»", proxy.name)
    };
    let title = format!("{exit}, {}", proxy.scheme.to_uppercase());
    (exit, title)
}

fn address(state: &State) -> String {
    match has_exit(state.link.phase) {
        false => String::new(),
        true if state.ip.is_empty() => "IP появится после проверки".into(),
        true => state.ip.clone(),
    }
}

fn average_ms(points: &[LatencyPoint]) -> Option<u64> {
    let answered: Vec<u64> = points.iter().filter_map(|p| p.1).collect();
    (!answered.is_empty()).then(|| (answered.iter().sum::<u64>() as f64 / answered.len() as f64).round() as u64)
}

/// Что стоит слева внизу панели.
#[derive(Clone, Copy, PartialEq)]
enum Summary {
    Check,
    Uptime,
    Average,
    Nothing,
}

#[component]
pub fn ConnPanel(
    checked: RwSignal<Option<Checked>>,
    checking: RwSignal<bool>,
    #[prop(into)] on_check: Callback<()>,
    #[prop(into)] on_details: Callback<()>,
) -> impl IntoView {
    let st = St::get();
    let latency = Store::get().latency;
    let phase = st.pick(|s| s.link.phase);
    let since = st.pick(|s| s.link.since);
    let live = Memo::new(move |_| phase.get() == LinkPhase::Online);
    let shown = Memo::new(move |_| latency.with(|points| visible_latency(points, phase.get(), since.get())));
    let exit = st.pick(exit_line);
    let empty = Memo::new(move |_| {
        if phase.get() == LinkPhase::Off { "Замеры появятся после включения" } else { "Замеров пока нет" }
    });
    view! {
        <section class="panel conn">
            <header>
                <div class="grow">
                    <h2>"Соединение"</h2>
                    <p title=move || exit.with(|e| e.1.clone())>{move || exit.with(|e| e.0.clone())}</p>
                </div>
                <Button size=Size::Small busy=checking on:click=move |_| on_check.run(())>"Проверить"</Button>
            </header>

            <Now phase=phase live=live shown=shown />

            <div class="plotbox">
                <LatencyChart points=shown live=live empty=empty />
            </div>

            <Footer live=live shown=shown checked=checked checking=checking on_details=on_details />
        </section>
    }
}

/// Число задержки с оценкой и адрес выхода.
#[component]
fn Now(phase: Memo<LinkPhase>, live: Memo<bool>, shown: Memo<Vec<LatencyPoint>>) -> impl IntoView {
    let st = St::get();
    let last = Memo::new(move |_| shown.with(|points| points.last().map(|p| p.1)));
    let ip = st.pick(address);
    let has_ip = st.pick(|s| !s.ip.is_empty());
    view! {
        <div class="conn-now">
            <Show when=move || live.get() fallback=move || view! { <b class="conn-off">{move || no_link(phase.get())}</b> }>
                <b>{move || last.get().flatten().map_or("— мс".into(), |ms| format!("{ms} мс"))}</b>
                <span class=move || format!("st {}", quality(last.get()).0)>{move || quality(last.get()).1}</span>
            </Show>
            <span class="grow" class:mono=move || has_ip.get()>{move || ip.get()}</span>
        </div>
    }
}

/// Итог проверки или время работы, справа — замер скорости.
#[component]
fn Footer(
    live: Memo<bool>,
    shown: Memo<Vec<LatencyPoint>>,
    checked: RwSignal<Option<Checked>>,
    checking: RwSignal<bool>,
    on_details: Callback<()>,
) -> impl IntoView {
    // живёт вместе с панелью: замер не забывается, пока связи нет
    let speed = use_speed();
    let on_since = St::get().pick(|s| s.on_since);
    let average = Memo::new(move |_| shown.with(|points| average_ms(points)));
    let problems = Memo::new(move |_| checked.with(|c| c.as_ref().map(Checked::problems)));
    let problem_count = Signal::derive(move || problems.get().unwrap_or_default());
    let checked_at = Signal::derive(move || checked.with(|c| c.as_ref().map_or(0, |c| c.at)));
    let summary = Memo::new(move |_| match problems.get() {
        Some(problems) if !checking.get() && (live.get() || problems > 0) => Summary::Check,
        _ if !live.get() => Summary::Nothing,
        _ if on_since.get() != 0 => Summary::Uptime,
        _ if average.get().is_some() => Summary::Average,
        _ => Summary::Nothing,
    });
    view! {
        <footer>
            {move || match summary.get() {
                Summary::Check => Some(view! { <CheckResult problems=problem_count at=checked_at on_open=on_details /> }.into_any()),
                Summary::Uptime => Some(view! { <Uptime since=on_since /> }.into_any()),
                Summary::Average => Some(view! { <span class="uptime">"В среднем " {move || average.get()} " мс"</span> }.into_any()),
                Summary::Nothing => None,
            }}
            <span class="grow"></span>
            <Show when=move || live.get()>
                <SpeedMeter speed=speed />
            </Show>
        </footer>
    }
}

#[component]
fn SpeedMeter(speed: Speed) -> impl IntoView {
    let result = move || speed.mbit.get().filter(|_| !speed.measuring.get()).map(|mbit| (fmt_speed(mbit), " Мбит/с"));
    let action = move || {
        if speed.measuring.get() {
            "Измеряю скорость…"
        } else if speed.mbit.get().is_some() {
            "Ещё раз"
        } else {
            "Измерить скорость"
        }
    };
    view! {
        <span class="speed">
            {result}
            <button type="button" class="link" on:click=move |_| speed.measure() disabled=move || speed.measuring.get()>{action}</button>
        </span>
    }
}
