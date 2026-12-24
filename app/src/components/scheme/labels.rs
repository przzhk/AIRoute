//! Весь текст поля. Стоит в двух слоях: светлый на нейтральном поле и чернильный внутри заливки,
//! поэтому цвет букв меняется ровно по краю разливающегося цвета. Второй слой для чтения с экрана скрыт.

use super::geometry::Layout;
use super::stations::{Station, StationId};
use super::words::{explain, proxy_label, state_word, Facts};
use crate::kit::format::{country_name, list_text};
use crate::store::{St, Store};
use airoute_contract::{LinkPhase, State};
use leptos::prelude::*;

/// Фраза под словом состояния.
fn sentence(state: &State, retry_in: Option<i64>) -> String {
    explain(&Facts {
        phase: state.link.phase,
        country: &state.country,
        country_name: &country_name(&state.country),
        reason: &state.link.reason,
        on_backup: state.link.on_backup,
        proxy: state.proxies.iter().find(|p| Some(&p.id) == state.active.as_ref()).map_or("", |p| &p.name),
        protect: state.guard.protect,
        released: state.guard.released,
        frozen: state.guard.frozen.iter().map(|f| f.name.as_str()).collect(),
        retry_in,
    })
}

fn paragraph(text: Memo<String>) -> impl IntoView {
    view! { <p class="said-sub" title=move || text.get()>{move || text.get()}</p> }
}

/// Только эта строка перерисовывается раз в секунду, и только пока назначена следующая попытка.
#[component]
fn Counting() -> impl IntoView {
    let st = St::get();
    let at = st.pick(|s| s.link.next_try_at.unwrap_or_default());
    let left = Store::get().clock.read(move || ((at.get() as f64 - js_sys::Date::now()) / 1000.0).ceil().max(0.0) as i64);
    paragraph(Memo::new(move |_| {
        let left = left.get();
        st.with(|s| sentence(s, Some(left)))
    }))
}

#[component]
fn Waiting() -> impl IntoView {
    paragraph(St::get().pick(|s| sentence(s, None)))
}

#[component]
fn Sentence() -> impl IntoView {
    let counting = St::get().pick(|s| s.link.phase == LinkPhase::Reconnecting && s.link.next_try_at.is_some_and(|at| at != 0));
    view! { <Show when=move || counting.get() fallback=|| view! { <Waiting /> }><Counting /></Show> }
}

/// Название и статус одной станции справа от её плитки.
#[component]
fn StationLabel(layout: Memo<Layout>, row: Memo<(usize, Station)>) -> impl IntoView {
    let top = move || format!("{}px", layout.with(|l| l.branches.get(row.with(|r| r.0)).map_or(l.base, |b| b.y)));
    // за общей станцией прячутся адреса: подсказка их называет
    let domains = move || row.with(|(_, s)| (s.id == StationId::Rest).then(|| list_text(&s.domains[..s.domains.len().min(12)])));
    view! {
        <span class="st-label" style:left=move || layout.with(|l| format!("{}px", l.tile_x + l.tile + 14.0)) style:top=top
            style:width=move || layout.with(|l| format!("{}px", l.label_w))>
            <b title=move || row.with(|r| r.1.name.clone())>{move || row.with(|r| r.1.name.clone())}</b>
            <small title=domains>{move || row.with(|r| r.1.status)}</small>
        </span>
    }
}

/// Подпись под узлом главной линии.
#[component]
fn SpotName(layout: Memo<Layout>, x: fn(&Layout) -> f64, children: Children) -> impl IntoView {
    view! {
        <span class="spot-name" style:left=move || format!("{}px", layout.with(x))
            style:top=move || layout.with(|l| format!("{}px", l.base + l.proxy_r + 8.0))>{children()}</span>
    }
}

#[component]
pub fn Labels(
    layout: Memo<Layout>,
    stations: Memo<Vec<Station>>,
    /// Копия внутри заливки.
    copy: bool,
) -> impl IntoView {
    let st = St::get();
    let phase = st.pick(|s| s.link.phase);
    let country = st.pick(|s| country_name(&s.country));
    let on = st.pick(|s| s.on);
    let word = Memo::new(move |_| country.with(|c| state_word(phase.get(), c)));
    // длинное название страны не должно лезть на ветки
    let size = move || {
        let letters = word.with(|w| w.encode_utf16().count()) as f64;
        layout.with(|l| format!("{}px", l.word.min(((l.text_max + 60.0) / (letters * 0.8)).floor())))
    };
    view! {
        <div class="labels" aria-hidden=copy.then_some("true")>
            <div class="said" style:left=move || format!("{}px", layout.with(|l| l.pad)) style:top=move || format!("{}px", layout.with(|l| l.word_top))
                style:width=move || format!("{}px", layout.with(|l| l.text_max))>
                <h1 style:font-size=size role=(!copy).then_some("status")>{move || word.get()}</h1>
                <Sentence />
            </div>
            <SpotName layout=layout x=|l| l.pc_x>"Компьютер"</SpotName>
            <SpotName layout=layout x=|l| l.sw_x>"AIRoute "{move || if on.get() { "включён" } else { "выключен" }}</SpotName>
            <SpotName layout=layout x=|l| l.proxy_x>{move || country.with(|c| proxy_label(phase.get(), c))}</SpotName>
            <div aria-hidden="true">
                <For each=move || stations.get().into_iter().enumerate() key=|(_, s)| s.id let:item>
                    <StationLabel layout=layout row=super::field::row(stations, item) />
                </For>
            </div>
        </div>
    }
}
