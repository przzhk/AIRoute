//! Линии схемы. Три слоя лежат друг на друге: серые пути, лаймовый передний край на нейтральном поле
//! и чернила поверх залитого цвета (внутри заливки).

use super::geometry::{length, rounded, trim, Branch, Layout};
use super::stations::Station;
use leptos::prelude::*;

fn trunk(l: &Layout) -> String {
    format!("M{} {}H{}", l.pc_x, l.base, l.fork_x)
}

fn branches<'a>(l: &'a Layout, stations: &'a [Station], on: bool) -> impl Iterator<Item = &'a Branch> {
    let wanted = move |i: usize| stations.get(i).is_some_and(|s| s.on) == on;
    l.branches.iter().enumerate().filter(move |(i, _)| wanted(*i)).map(|(_, branch)| branch)
}

fn joined(l: &Layout, stations: &[Station]) -> String {
    branches(l, stations, true).map(|b| b.d.as_str()).collect()
}

/// Ствол вместе с ветками включённых станций.
fn live(layout: Memo<Layout>, stations: Memo<Vec<Station>>) -> Memo<String> {
    Memo::new(move |_| layout.with(|l| stations.with(|s| trunk(l) + &joined(l, s))))
}

#[component]
fn Svg(layout: Memo<Layout>, #[prop(into)] class: Signal<String>, #[prop(optional)] reach: bool, children: Children) -> impl IntoView {
    view! {
        <svg class=move || format!("net {}", class.get()) width=move || layout.with(|l| l.w) height=move || layout.with(|l| l.h)
            viewBox=move || layout.with(|l| format!("0 0 {} {}", l.w, l.h)) aria-hidden="true" data-reach=reach.then_some("true")>
            {children()}
        </svg>
    }
}

#[component]
pub fn RestLines(layout: Memo<Layout>, stations: Memo<Vec<Station>>, off: Memo<bool>) -> impl IntoView {
    let main = move || {
        layout.with(|l| if off.get() { format!("M{} {}H{}M{} {}H{}", l.pc_x, l.base, l.gap.0, l.gap.1, l.base, l.proxy_x) } else { trunk(l) })
    };
    let ways = Memo::new(move |_| layout.with(|l| stations.with(|s| joined(l, s))));
    view! {
        <Svg layout=layout class="rest">
            <path d=main />
            <Show when=move || !off.get()><path d=ways /></Show>
        </Svg>
    }
}

/// Выключенная программа висит на сером отрезке, не доставая до развилки. Рисуется поверх заливки.
#[component]
pub fn LooseLines(layout: Memo<Layout>, stations: Memo<Vec<Station>>) -> impl IntoView {
    let hanging = move || {
        layout.with(|l| {
            stations.with(|s| {
                branches(l, s, false).map(|b| rounded(&trim(&b.points, 26.0_f64.max(length(&b.points) * 0.4)))).collect::<String>()
            })
        })
    };
    view! { <Svg layout=layout class="loose"><path d=hanging /></Svg> }
}

#[component]
pub fn LiveEdge(layout: Memo<Layout>, stations: Memo<Vec<Station>>) -> impl IntoView {
    let d = live(layout, stations);
    view! { <Svg layout=layout class="edge" reach=true><path d=d /></Svg> }
}

#[component]
pub fn InkLines(layout: Memo<Layout>, stations: Memo<Vec<Station>>, broken: Memo<bool>) -> impl IntoView {
    let d = live(layout, stations);
    let ghost = Signal::derive(move || if broken.get() { "ghost on".to_string() } else { "ghost".to_string() });
    view! {
        <Svg layout=layout class=ghost><path d=d /></Svg>
        <Svg layout=layout class="ink" reach=true><path d=d /></Svg>
    }
}
