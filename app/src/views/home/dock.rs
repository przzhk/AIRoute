//! Низ главной: задержка за 10 минут и защита от утечки с последними событиями.

use super::event_list::EventList;
use crate::components::button::{Button, Size, Variant};
use crate::components::latency_chart::LatencyChart;
use crate::components::sheet::Sheet;
use crate::components::switch::Switch;
use crate::kit::latency::visible_latency;
use crate::kit::verdict::UNPROTECTED;
use crate::store::{St, Store};
use airoute_contract::{LinkPhase, OptionName};
use leptos::prelude::*;

/// Сколько последних событий видно сразу.
const RECENT: usize = 3;

#[component]
pub fn LatencyCard(phase: Memo<LinkPhase>) -> impl IntoView {
    let latency = Store::get().latency;
    let since = St::get().pick(|s| s.link.since);
    let live = Memo::new(move |_| phase.get() == LinkPhase::Online);
    let shown = Memo::new(move |_| latency.with(|points| visible_latency(points, phase.get(), since.get())));
    let last = Memo::new(move |_| shown.with(|points| points.last().and_then(|p| p.1)).filter(|_| live.get()));
    let empty = Memo::new(move |_| if phase.get() == LinkPhase::Off { "Появится после включения" } else { "Замеров пока нет" });
    view! {
        <section class="card lat" aria-label="Задержка">
            <div class="card-h">
                <h2>"Задержка"</h2>
                {move || last.get().map(|ms| view! { <span class="end num-big">{ms}" мс"</span> })}
            </div>
            <LatencyChart points=shown live=live empty=empty />
            <div class="axis" aria-hidden="true"><span>"10 мин"</span><span>"сейчас"</span></div>
        </section>
    }
}

#[component]
pub fn GuardCard() -> impl IntoView {
    let store = Store::get();
    let protect = St::get().pick(|s| s.guard.protect);
    let events = store.link_events.list();
    let recent = Memo::new(move |_| {
        let count = if protect.get() { RECENT } else { RECENT - 1 };
        events.with(|events| events.iter().take(count).cloned().collect::<Vec<_>>())
    });
    let any = Memo::new(move |_| events.with(|events| !events.is_empty()));
    let all = RwSignal::new(false);
    view! {
        <section class="card guard" aria-label="Защита от утечки">
            <div class="card-h">
                <h2>"Защита от утечки"</h2>
                <span class="end">
                    <Show when=move || any.get()>
                        <Button size=Size::Small variant=Variant::Ghost on:click=move |_| all.set(true)>"Журнал"</Button>
                    </Show>
                    <Switch label="Защита от утечки" on=protect on_change=move |v| store.set_option(OptionName::Protect, v) />
                </span>
            </div>
            <Show when=move || !protect.get()>
                <p class="note">"Защита выключена: "{UNPROTECTED}</p>
            </Show>
            <Show when=move || any.get() fallback=|| view! { <p class="quiet">"Обрывов не было"</p> }>
                <EventList events=recent />
            </Show>
            <Sheet open=all on_close=move |()| all.set(false) title="Журнал связи" drawer=true>
                <EventList events=events />
            </Sheet>
        </section>
    }
}
