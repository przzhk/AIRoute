//! Всё вместе с запуска программы. Сайты по спискам показаны в их строках, здесь только остальные.

use super::sites::SiteTable;
use crate::components::button::{Button, Size};
use crate::components::panel::Panel;
use crate::ipc::api;
use crate::kit::format::fmt_bytes;
use crate::store::{quietly, Store};
use airoute_contract::{ConnLog, HostStat, Stats};
use leptos::prelude::*;

/// Сколько последних соединений показывает журнал.
const LOG_ROWS: usize = 80;

fn time_of(ts: i64) -> String {
    js_sys::Date::new(&(ts as f64).into()).to_locale_time_string("ru-RU").into()
}

fn lasted(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} мс")
    } else {
        format!("{} с", (ms + 500) / 1000)
    }
}

/// Строки журнала стоят по местам: новое соединение меняет текст, а не переставляет узлы.
#[component]
fn JournalRow(entry: Memo<ConnLog>) -> impl IntoView {
    let via = move || entry.with(|l| l.error.clone().unwrap_or_else(|| l.via.clone()));
    view! {
        <tr>
            <td>{move || time_of(entry.with(|l| l.ts))}</td>
            <td><span class="mono clip" title=move || entry.with(|l| l.host.clone())>{move || entry.with(|l| l.host.clone())}</span></td>
            <td><span class=move || if entry.with(|l| l.error.is_some()) { "bad clip" } else { "clip" } title=via>{via}</span></td>
            <td class="n">{move || fmt_bytes(entry.with(|l| l.up + l.down))}</td>
            <td class="n">{move || lasted(entry.with(|l| l.ms))}</td>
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
        <table class="sites journal">
            <thead><tr><th>"Время"</th><th>"Сайт"</th><th>"Прокси"</th><th class="n">"Трафик"</th><th class="n">"Длилось"</th></tr></thead>
            <tbody>
                <For each=places key=|place| *place children=row />
            </tbody>
        </table>
    }
}

#[component]
pub fn TrafficPanel(rest: Memo<Vec<HostStat>>) -> impl IntoView {
    let store = Store::get();
    let stats = store.stats;
    let total = move |read: fn(&Stats) -> u64| stats.with(|s| s.as_ref().map_or(0, read));
    let empty = Memo::new(move |_| stats.with(|s| s.as_ref().is_none_or(|s| s.hosts.is_empty())));
    let log = Memo::new(move |_| stats.with(|s| s.as_ref().map(|s| s.log.clone()).unwrap_or_default()));
    let show_log = RwSignal::new(false);
    let reset = move |_| quietly(api::reset_stats(), move |()| store.reload_stats());
    view! {
        <div class="sec-row">
            <h2 class="sec">"Трафик с запуска AIRoute"</h2>
            <Button size=Size::Small on:click=reset>"Сбросить счётчики"</Button>
        </div>
        <Panel pad=true>
            <dl class="totals">
                <div><dt>"Скачано"</dt><dd>{move || fmt_bytes(total(|s| s.total_down))}</dd></div>
                <div><dt>"Отправлено"</dt><dd>{move || fmt_bytes(total(|s| s.total_up))}</dd></div>
                <div><dt>"Соединений сейчас"</dt><dd>{move || total(|s| s.active)}</dd></div>
            </dl>
            <Show when=move || empty.get()>
                <p class="hint">"Здесь появятся сайты, которые прошли через прокси."</p>
            </Show>
            <Show when=move || rest.with(|r| !r.is_empty())>
                <h3 class="rest-title">"Сайты вне списков"</h3>
                <SiteTable hosts=rest />
            </Show>
            <button type="button" class="link" aria-expanded=move || show_log.get().to_string() on:click=move |_| show_log.update(|s| *s = !*s)>
                {move || if show_log.get() { "Скрыть журнал соединений" } else { "Показать журнал соединений" }}
            </button>
            <Show when=move || show_log.get()>
                <Show when=move || log.with(|l| !l.is_empty()) fallback=|| view! { <p class="hint">"Соединений пока не было."</p> }>
                    <Journal log=log />
                </Show>
            </Show>
        </Panel>
    }
}
