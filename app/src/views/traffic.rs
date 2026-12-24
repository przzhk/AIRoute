//! Трафик с запуска программы: сколько прошло, последние соединения и сайты.

use super::sites::SiteTable;
use crate::components::button::Button;
use crate::components::seg::Seg;
use crate::ipc::api;
use crate::kit::format::{country_name, fmt_bytes};
use crate::store::{quietly, St, Store};
use airoute_contract::{ConnLog, Stats};
use leptos::prelude::*;

/// Сколько последних соединений показывает журнал.
const LOG_ROWS: usize = 80;

fn time_of(ts: i64) -> String {
    js_sys::Date::new(&(ts as f64).into()).to_locale_time_string("ru-RU").into()
}

/// Строки журнала стоят по местам: новое соединение меняет текст, а не переставляет узлы.
#[component]
fn JournalRow(entry: Memo<ConnLog>) -> impl IntoView {
    let host = move || entry.with(|l| l.host.clone());
    let error = move || entry.with(|l| l.error.clone());
    view! {
        <tr>
            <th scope="row">{move || time_of(entry.with(|l| l.ts))}</th>
            <td class="mono" title=host>{host}</td>
            <td class:bad=move || error().is_some() title=error>{move || error().unwrap_or_else(|| entry.with(|l| l.via.clone()))}</td>
            <td class="n">{move || fmt_bytes(entry.with(|l| l.up + l.down))}</td>
        </tr>
    }
}

#[component]
fn Journal(log: Memo<Vec<ConnLog>>) -> impl IntoView {
    let places = move || 0..log.with(|log| log.len().min(LOG_ROWS));
    let row = move |place: usize| {
        let first = log.with_untracked(|log| log[place].clone());
        // место опустело: строка доживает со старым соединением
        let entry = Memo::new(move |_| log.with(|log| log.get(place).cloned()).unwrap_or_else(|| first.clone()));
        view! { <JournalRow entry=entry /> }
    };
    view! {
        <table class="journal">
            <thead><tr><th scope="col">"Время"</th><th scope="col">"Адрес"</th><th scope="col">"Путь"</th><th scope="col" class="n">"Объём"</th></tr></thead>
            <tbody>
                <For each=places key=|place| *place children=row />
            </tbody>
        </table>
    }
}

/// Содержимое листа «Трафик с запуска».
#[component]
pub fn Traffic() -> impl IntoView {
    let store = Store::get();
    let stats = store.stats;
    let total = move |read: fn(&Stats) -> u64| stats.with(|s| s.as_ref().map_or(0, read));
    let log = Memo::new(move |_| stats.with(|s| s.as_ref().map(|s| s.log.clone()).unwrap_or_default()));
    let hosts = Memo::new(move |_| stats.with(|s| s.as_ref().map(|s| s.hosts.clone()).unwrap_or_default()));
    let empty = Memo::new(move |_| log.with(Vec::is_empty) && hosts.with(Vec::is_empty));
    let by_site = RwSignal::new(false);
    let country = St::get().pick(|s| country_name(&s.country));
    let reset = move |_| quietly(api::reset_stats(), move |()| store.reload_stats());
    view! {
        <dl class="figs">
            <div><dt>"Скачано"</dt><dd>{move || fmt_bytes(total(|s| s.total_down))}</dd></div>
            <div><dt>"Отправлено"</dt><dd>{move || fmt_bytes(total(|s| s.total_up))}</dd></div>
            <div title=move || country.get()><dt>"Открыто сейчас"</dt><dd>{move || total(|s| s.active)}</dd></div>
        </dl>
        <Show when=move || !empty.get() fallback=|| view! { <p class="muted">"Здесь появятся сайты, которые откроют ваши программы"</p> }>
            <Seg label="Что показать" value=by_site options=[(false, "Соединения"), (true, "Сайты")] on_change=move |v| by_site.set(v) />
            <Show when=move || by_site.get() fallback=move || view! { <Journal log=log /> }>
                <div class="sites-all"><SiteTable hosts=hosts /></div>
            </Show>
            <div class="btns"><Button on:click=reset>"Сбросить счётчики"</Button></div>
        </Show>
    }
}
