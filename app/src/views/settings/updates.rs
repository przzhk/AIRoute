//! Обновления: пока новой версии нет — одна строка, нашлась — карточка с кнопкой и ходом загрузки.

use crate::components::button::{Button, Size, Variant};
use crate::components::progress_line::ProgressLine;
use crate::components::row::Row;
use crate::ipc::api;
use crate::kit::update_panel::{note_lines, update_step, UpdateFacts, UpdateStep};
use crate::kit::when::fmt_when;
use crate::store::{St, Store};
use airoute_contract::LinkPhase;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Сколько строк «что нового» видно сразу.
const SHOWN: usize = 3;

/// Одна строка о том, что с обновлением.
fn words(step: UpdateStep, percent: Option<u8>, reason: &str, offline: bool) -> String {
    match step {
        UpdateStep::Never => "Обновления ещё не проверяли".into(),
        UpdateStep::Latest => "Последняя версия".into(),
        UpdateStep::Checking => "Проверяю обновления".into(),
        UpdateStep::Uncheckable if offline => "Нет сети, проверить обновления нельзя".into(),
        UpdateStep::Uncheckable | UpdateStep::Failed => reason.into(),
        UpdateStep::Available if offline => "Нет сети: обновить получится, когда она вернётся".into(),
        UpdateStep::Available => String::new(),
        UpdateStep::Downloading => percent.map_or_else(|| "Скачиваю".into(), |percent| format!("Скачиваю: {percent} %")),
        UpdateStep::Installing => "Устанавливаю, AIRoute перезапустится сам".into(),
    }
}

#[component]
pub fn Updates() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    // программа могла найти версию сама, ещё до открытия этой страницы
    let update = store.update.now();
    let new_version = Memo::new(move |_| update.with(|u| u.found.as_ref().map(|release| release.version.clone())));
    let found = Memo::new(move |_| new_version.with(Option::is_some));
    let notes = Memo::new(move |_| note_lines(update.with(|u| u.found.as_ref().and_then(|r| r.notes.clone())).as_deref()));
    let percent = Memo::new(move |_| update.with(|u| u.percent));
    let installing = Memo::new(move |_| update.with(|u| u.installing));
    let error = Memo::new(move |_| update.with(|u| u.error.clone()));
    let checking = RwSignal::new(false);
    let check_error = RwSignal::new(None::<String>);
    let offline = st.pick(|s| s.link.phase == LinkPhase::Offline);
    // ноль — тоже «не проверяли»
    let checked_at = st.pick(|s| s.last_update_check.filter(|&at| at != 0));
    let version = st.pick(|s| s.version.clone());

    let step = Memo::new(move |_| {
        update_step(UpdateFacts {
            found: found.get(),
            installing: installing.get(),
            percent: percent.get(),
            failed: error.with(Option::is_some),
            checking: checking.get(),
            check_failed: check_error.with(Option::is_some),
            offline: offline.get(),
            checked: checked_at.get().is_some(),
        })
    });
    // «сегодня» со временем становится «вчера»
    let when = store.clock.read(move || checked_at.get().map_or_else(String::new, |at| fmt_when(at, js_sys::Date::now() as i64)));
    let said = Memo::new(move |_| {
        let reason = if found.get() { error.get() } else { check_error.get() };
        words(step.get(), percent.get(), reason.as_deref().unwrap_or_default(), offline.get())
    });
    let check = move |_| {
        checking.set(true);
        check_error.set(None);
        spawn_local(async move {
            match api::check_update().await {
                Ok(info) => store.update.note_found(info.release.filter(|_| info.available)),
                Err(e) => {
                    check_error.try_set(Some(e));
                }
            }
            checking.try_set(false);
        });
    };

    let bad = Memo::new(move |_| matches!(step.get(), UpdateStep::Uncheckable | UpdateStep::Failed));
    let info = Signal::derive(move || {
        let source = "Новые версии берутся с GitHub и ставятся, только если подписаны автором";
        when.with(|when| if when.is_empty() { source.into() } else { format!("Проверено {when}. {source}") })
    });
    let title = Signal::derive(move || format!("AIRoute {}", version.get()));
    let note = Signal::derive(move || Some(said.get()));
    let loading = Memo::new(move |_| matches!(step.get(), UpdateStep::Downloading | UpdateStep::Installing));
    // пока ставится, доли нет: по линии бежит отрезок
    let share = Memo::new(move |_| percent.get().filter(|_| step.get() == UpdateStep::Downloading));
    let all = RwSignal::new(false);
    let shown = move || {
        let limit = if all.get() { usize::MAX } else { SHOWN };
        notes.with(|lines| lines.iter().take(limit).map(|line| view! { <li>{line.clone()}</li> }).collect_view())
    };

    view! {
        <Show when=move || found.get() fallback=move || view! {
            <section class="list" aria-label="Обновления">
                <Row title=title note=note info=info>
                    <Button size=Size::Small busy=checking on:click=check>{move || if bad.get() { "Повторить" } else { "Проверить" }}</Button>
                </Row>
            </section>
        }>
            <section class="update" aria-label="Обновления">
                <div class="ver"><b>{move || new_version.get()}</b><span class="muted">"сейчас "{move || version.get()}</span></div>
                <Show when=move || step.get() == UpdateStep::Available && notes.with(|n| !n.is_empty())>
                    <ul>{shown}</ul>
                </Show>
                <Show when=move || loading.get()>
                    <ProgressLine percent=share label="Загрузка обновления".to_string() />
                </Show>
                <Show when=move || said.with(|text| !text.is_empty())>
                    <p role="status" class=move || if bad.get() { "bad" } else { "muted" }>{move || said.get()}</p>
                </Show>
                <Show when=move || !loading.get()>
                    <div class="btns">
                        <Button variant=Variant::Primary disabled=offline on:click=move |_| store.update.start()>
                            {move || if step.get() == UpdateStep::Failed { "Повторить" } else { "Обновить" }}
                        </Button>
                        <Show when=move || step.get() == UpdateStep::Available && notes.with(|n| n.len() > SHOWN)>
                            <Button variant=Variant::Ghost on:click=move |_| all.update(|a| *a = !*a)>{move || if all.get() { "Свернуть" } else { "Все изменения" }}</Button>
                        </Show>
                    </div>
                </Show>
            </section>
        </Show>
    }
}
