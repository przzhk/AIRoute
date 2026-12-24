//! Поле со схемой линий на главной: компьютер, выключатель, прокси и станции программ. Цвет поля и есть состояние.

use super::canvas::Canvas;
use super::capsules::use_capsules;
use super::geometry::{layout, Layout};
use super::labels::Labels;
use super::size::use_size;
use super::stations::{stations, Station, StationId};
use crate::components::app_icon::AppIcon;
use crate::components::ico::{Ico, Icon};
use crate::kit::routing::app_key;
use crate::store::{St, Store};
use airoute_contract::{AppId, LinkPhase};
use leptos::html::Div;
use leptos::prelude::*;
use std::collections::HashMap;

/// Значки, которые сами уже плитки: занимают станцию целиком, под ними их же цвет, иначе по скруглениям сквозит белое.
/// Остальные знаки лежат прямо на белой плитке станции.
fn full_colour(art: &str) -> Option<&'static str> {
    match art {
        "chatgpt" => Some("#fff"),
        "cursor" => Some("#000"),
        _ => None,
    }
}

/// Строка станции в списке: место и то, что в ней сейчас. Убранная станция до исчезновения хранит прежнее.
pub(super) fn row(list: Memo<Vec<Station>>, first: (usize, Station)) -> Memo<(usize, Station)> {
    let id = first.1.id;
    Memo::new(move |prev: Option<&(usize, Station)>| {
        let now = list.with(|list| list.iter().enumerate().find(|(_, s)| s.id == id).map(|(i, s)| (i, s.clone())));
        now.or_else(|| prev.cloned()).unwrap_or_else(|| first.clone())
    })
}

#[component]
fn StationButton(layout: Memo<Layout>, row: Memo<(usize, Station)>, on_station: Callback<StationId>) -> impl IntoView {
    let icons = Store::get().native.icons();
    let id = row.with_untracked(|r| r.1.id);
    let y = move || layout.with(|l| l.branches.get(row.with(|r| r.0)).map_or(l.base, |b| b.y));
    let distance = Memo::new(move |_| {
        let y = y();
        layout.with(|l| (l.tile_x - l.pc_x).hypot(y - l.base))
    });
    let tile = Memo::new(move |_| layout.with(|l| l.tile));
    let on = Memo::new(move |_| row.with(|r| r.1.on));
    let frozen = Memo::new(move |_| row.with(|r| r.1.frozen));
    let delay = move || (!frozen.get()).then(|| format!("{}ms", row.with(|r| r.0) * 70));
    // у станции остальных адресов значок есть, только когда за ней один сервис
    let art = Memo::new(move |_| row.with(|(_, s)| if s.id == StationId::Rest { s.logo.clone() } else { Some(s.id.key().to_string()) }));
    let full = Memo::new(move |_| art.with(|art| art.as_deref().and_then(full_colour)));
    let tile_px = move || format!("{}px", tile.get());
    view! {
        <button type="button" class="station" on:click=move |_| on_station.run(id) data-on=move || on.get().then_some("true")
            data-frozen=move || frozen.get().then_some("true") title=move || row.with(|r| r.1.name.clone())
            aria-label=move || row.with(|(_, s)| format!("{}: {}. Открыть в «Программах»", s.name, s.status.to_lowercase()))
            style:left=move || layout.with(|l| format!("{}px", l.tile_x - 8.0))
            style:top=move || format!("{}px", y() - tile.get() / 2.0 - 5.0)
            style:width=move || layout.with(|l| format!("{}px", l.tile + l.label_w + 26.0))
            style:height=move || format!("{}px", tile.get() + 10.0)>
            <span class="st-tile" data-art=move || art.with(|art| art.as_ref().map(|_| if full.get().is_some() { "full" } else { "mark" }))
                data-settle=move || on.get().then(|| distance.get().to_string()) style:width=tile_px style:height=tile_px
                style:background=move || full.get() style=("--ring", move || layout.with(|l| format!("{}px", l.ring))) style:transition-delay=delay>
                <Show when=move || on.get()><i class="ring" data-at=move || distance.get().to_string()></i></Show>
                <StationArt art=art full=full icons=icons size=tile />
                <span class="ice" aria-hidden="true" style:transition-delay=delay><Ico icon=Icon::SNOW /></span>
            </span>
        </button>
    }
}

/// Значок станции: программа или сервис, а без них общий знак сети.
#[component]
fn StationArt(art: Memo<Option<String>>, full: Memo<Option<&'static str>>, icons: Signal<HashMap<AppId, String>>, size: Memo<f64>) -> impl IntoView {
    let known = Memo::new(move |_| art.with(Option::is_some));
    let id = Signal::derive(move || art.get().unwrap_or_default());
    // настоящий значок из exe есть только у программ и только он занимает плитку целиком
    let icon = Signal::derive(move || {
        full.get()?;
        let id = id.get();
        icons.with(|icons| icons.iter().find(|(app, _)| app_key(**app) == id).map(|(_, icon)| icon.clone()))
    });
    view! {
        <Show when=move || known.get() fallback=|| view! { <Ico icon=Icon::PROXY /> }>
            <AppIcon id=id icon=icon size=size />
        </Show>
    }
}

#[component]
pub fn Field(#[prop(into)] on_toggle: Callback<()>, #[prop(into)] on_station: Callback<StationId>, #[prop(into)] on_proxy: Callback<()>) -> impl IntoView {
    let st = St::get();
    let installed = Store::get().native.installed();
    let node = NodeRef::<Div>::new();
    let capsules = NodeRef::<Div>::new();
    let size = use_size(node);
    let list = Memo::new(move |_| installed.with(|installed| st.with(|state| stations(state, installed))));
    let count = Memo::new(move |_| list.with(Vec::len));
    let placed = Memo::new(move |_| size.get().map(|s| layout(s.w, s.h, count.get())));
    use_capsules(capsules, placed, list, st.pick(|s| s.link.phase == LinkPhase::Online));
    let l = Memo::new(move |_| placed.get().unwrap_or_default());

    view! {
        <Canvas node=node layout=placed stations=list on_toggle=on_toggle on_proxy=on_proxy
            labels=move |layout, copy| view! { <Labels layout=layout stations=list copy=copy /> }>
            <div class="caps" node_ref=capsules aria-hidden="true"></div>
            <For each=move || list.get().into_iter().enumerate() key=|(_, s)| s.id let:item>
                <StationButton layout=l row=row(list, item) on_station=on_station />
            </For>
        </Canvas>
    }
}
