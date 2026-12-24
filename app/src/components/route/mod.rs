//! Маршрут: линия от выключателя через страну прокси к программам. По её форме видно состояние:
//! включено — поднимается через страну, выключено — идёт понизу мимо неё, беда — обрыв или барьер.

pub mod power;
pub mod stations;
pub mod words;

use self::stations::{Station, StationId};
use self::words::exit_label;
use crate::components::app_icon::AppIcon;
use crate::components::flag::Flag;
use crate::components::ico::{Ico, Icon};
use crate::kit::format::country_name;
use crate::store::{St, Store};
use airoute_contract::LinkPhase;
use leptos::prelude::*;

/// Как проходит линия.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Понизу, мимо страны.
    Low,
    /// Точки: путь ещё прокладывается.
    Dotted,
    Whole,
    /// Обрыв перед страной.
    Broken,
    /// Дошла до страны и упёрлась в барьер.
    Wall,
}

fn shape(phase: LinkPhase) -> Shape {
    match phase {
        LinkPhase::Off => Shape::Low,
        LinkPhase::Starting => Shape::Dotted,
        LinkPhase::Online | LinkPhase::Checking => Shape::Whole,
        LinkPhase::Reconnecting | LinkPhase::Offline => Shape::Broken,
        LinkPhase::Blocked => Shape::Wall,
    }
}

const RISE: &str = "M0 100C55 100 45 0 100 0";
const TORN: &str = "M0 100C34.1 100 43.2 61.6 58.3 32.3";
const TORN_REST: &str = "M64.5 21.6C72.8 9 83.5 0 100 0";

/// Кусок подъёма: solid — сплошная линия, dots — точки на месте, где её нет.
fn rise(class: &'static str, solid: Option<&'static str>, dots: Option<&'static str>) -> impl IntoView {
    view! {
        <svg class=format!("rise {class}") viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
            {solid.map(|d| view! { <path class="case" d=d /><path class="ink" d=d /> })}
            {dots.map(|d| view! { <path class="ink rest" d=d /> })}
        </svg>
    }
}

/// Где стоит маршрут.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// Целиком, до программ.
    #[default]
    Home,
    /// Обрывается на стране: дальше места нет.
    Mini,
    /// То же в мастере; выключенный показывает, куда линия пойдёт.
    Setup,
}

/// Сама линия. Рисуется заново только при смене формы; тогда она прочерчивается, а при открытии страницы стоит сразу.
#[component]
pub fn RouteLine(phase: Memo<LinkPhase>, #[prop(optional)] place: Place) -> impl IntoView {
    let shape = Memo::new(move |_| shape(phase.get()));
    let first = StoredValue::new(true);
    move || {
        let shape = shape.get();
        let moved = !first.get_value();
        first.set_value(false);
        let a = if moved { "a drawn" } else { "a" };
        let flat = move |class: &str| format!("flat {class}{}", if moved { " drawn" } else { "" });
        let whole = place == Place::Home;
        let top = move |class: &str| whole.then(|| view! { <div class=flat(class)></div> });
        match shape {
            Shape::Low if place == Place::Setup => rise(a, None, Some(RISE)).into_any(),
            Shape::Low => view! {
                <div class=flat("low")></div>
                {whole.then(|| rise(if moved { "b drawn" } else { "b" }, Some(RISE), None))}
                {top("tail")}
            }
            .into_any(),
            Shape::Whole => view! { {rise(a, Some(RISE), None)}{top("top")} }.into_any(),
            Shape::Dotted => view! { {rise(a, None, Some(RISE))}{top("top dots rest")} }.into_any(),
            Shape::Broken => view! { {rise(a, Some(TORN), Some(TORN_REST))}{top("top dots rest")} }.into_any(),
            Shape::Wall => view! { {rise(a, Some(RISE), None)}<span class="wall"></span>{top("top dots rest")} }.into_any(),
        }
    }
}

/// Страна выхода активного прокси: названная программой, а пока её нет — та, где он выходил в прошлый раз.
pub fn use_exit() -> Memo<String> {
    let st = St::get();
    let known = Store::get().countries;
    let now = st.pick(|s| (s.country.clone(), s.active.clone()));
    Memo::new(move |_| {
        let (country, active) = now.get();
        if country.is_empty() { active.and_then(|id| known.of(&id)).unwrap_or_default() } else { country }
    })
}

/// Круг страны: флаг, а при беде крестик или «нет сети».
#[component]
pub fn CountryNode(phase: Memo<LinkPhase>) -> impl IntoView {
    let country = use_exit();
    let broken = Memo::new(move |_| match phase.get() {
        LinkPhase::Reconnecting => Some(Icon::X),
        LinkPhase::Offline => Some(Icon::NO_NET),
        _ => None,
    });
    view! {
        <span class="node">
            {move || match broken.get() {
                Some(icon) => view! { <span class="x"><Ico icon=icon /></span> }.into_any(),
                None => view! { <Flag code=country /> }.into_any(),
            }}
        </span>
    }
}

/// Страна с названием и адресом выхода.
#[component]
pub fn Country(phase: Memo<LinkPhase>) -> impl IntoView {
    let country = use_exit();
    let label = Memo::new(move |_| exit_label(phase.get(), &country.with(|c| country_name(c))));
    let ip = St::get().pick(|s| if matches!(s.link.phase, LinkPhase::Online | LinkPhase::Checking | LinkPhase::Blocked) { s.ip.clone() } else { String::new() });
    view! {
        <div class="country">
            <CountryNode phase=phase />
            <strong class:long=move || label.with(|l| l.chars().count() > 13)>{move || label.get()}</strong>
            <Show when=move || ip.with(|ip| !ip.is_empty())>
                <span class="mono" title="Адрес, который видят сайты">{move || ip.get()}</span>
            </Show>
        </div>
    }
}

/// Программы на линии. Нажатие ведёт в «Программы» к этой строке.
#[component]
pub fn Stops(stations: Memo<Vec<Station>>, #[prop(into)] on_open: Callback<StationId>) -> impl IntoView {
    let native = Store::get().native;
    let row = move |id: StationId| {
        let station = Memo::new(move |last: Option<&Option<Station>>| {
            stations.with(|list| list.iter().find(|s| s.id == id).cloned()).or_else(|| last.cloned().flatten())
        });
        let read = move |f: fn(&Station) -> bool| Signal::derive(move || station.with(|s| s.as_ref().is_some_and(f)));
        let name = move || station.with(|s| s.as_ref().map(|s| s.name.clone()).unwrap_or_default());
        let status = move || station.with(|s| s.as_ref().map_or("", |s| s.status));
        let logo = Signal::derive(move || station.with(|s| s.as_ref().and_then(|s| s.logo.clone())).unwrap_or_else(|| id.key().into()));
        let icon = Signal::derive(move || match id {
            StationId::App(app) => native.icons().with(|icons| icons.get(&app).cloned()),
            StationId::Rest => None,
        });
        // словом названо только исключение: заморожен или идёт мимо прокси
        let off = St::get().pick(|s| s.link.phase == LinkPhase::Off);
        let exception = move || station.with(|s| s.as_ref().is_some_and(|s| s.frozen || (!s.on && !off.get())));
        view! {
            <button type="button" aria-label=move || format!("{}: {}", name(), status()) title=status on:click=move |_| on_open.run(id)>
                <AppIcon id=logo icon=icon live=read(|s| s.running) frozen=read(|s| s.frozen) />
                <span>{name}</span>
                <Show when=exception><small>{status}</small></Show>
            </button>
        }
    };
    view! {
        <nav class="stops" aria-label="Программы">
            <For each=move || stations.with(|list| list.iter().map(|s| s.id).collect::<Vec<_>>()) key=|id| *id children=row />
        </nav>
    }
}
