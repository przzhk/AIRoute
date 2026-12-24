//! Панель обновлений: что стоит, что нашлось и как идёт загрузка.

use crate::components::button::Button;
use crate::ipc::api;
use crate::kit::update_panel::{note_lines, update_step, UpdateFacts, UpdateStep};
use crate::kit::when::fmt_when;
use crate::store::{St, Store};
use airoute_contract::LinkPhase;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Сколько строк «что нового» видно сразу.
const SHOWN: usize = 5;

#[component]
fn Notes(lines: Memo<Vec<String>>) -> impl IntoView {
    let all = RwSignal::new(false);
    let shown = move || {
        let limit = if all.get() { usize::MAX } else { SHOWN };
        lines.with(|lines| lines.iter().take(limit).map(|line| view! { <li>{line.clone()}</li> }).collect_view())
    };
    view! {
        <Show when=move || lines.with(|l| !l.is_empty())>
            <ul class="upd-notes">{shown}</ul>
            <Show when=move || lines.with(|l| l.len() > SHOWN)>
                <button type="button" class="link" aria-expanded=move || all.get().to_string() on:click=move |_| all.update(|a| *a = !*a)>
                    {move || if all.get() { "Свернуть" } else { "Показать всё" }}
                </button>
            </Show>
        </Show>
    }
}

/// Линия между станциями: по ней идёт капсула, она заполняется загрузкой или рвётся при неудаче.
#[component]
fn Track(step: Memo<UpdateStep>, percent: Memo<Option<u8>>) -> impl IntoView {
    let loading = move || matches!(step.get(), UpdateStep::Downloading | UpdateStep::Installing);
    let filled = move || match step.get() {
        UpdateStep::Installing => 1.0,
        UpdateStep::Downloading => f64::from(percent.get().unwrap_or(0)) / 100.0,
        _ => 0.0,
    };
    // размер загрузки неизвестен или идёт проверка: по линии бежит отрезок
    let running = move || match step.get() {
        UpdateStep::Checking => true,
        UpdateStep::Downloading => percent.get().is_none(),
        _ => false,
    };
    view! {
        <div class="upd-track" data-broken=move || matches!(step.get(), UpdateStep::Failed | UpdateStep::Uncheckable).then_some("true")
            role=move || loading().then_some("progressbar") aria-label=move || loading().then_some("Загрузка обновления")
            aria-valuemin=move || loading().then_some("0") aria-valuemax=move || loading().then_some("100")
            aria-valuenow=move || percent.get().filter(|_| loading()) aria-hidden=move || (!loading()).then_some("true")>
            <i class="fill" style:transform=move || format!("scaleX({})", filled())></i>
            <Show when=running>
                <span class="run"><i></i></span>
            </Show>
        </div>
    }
}

fn step_name(step: UpdateStep) -> &'static str {
    match step {
        UpdateStep::Never => "never",
        UpdateStep::Latest => "latest",
        UpdateStep::Checking => "checking",
        UpdateStep::Uncheckable => "uncheckable",
        UpdateStep::Available => "available",
        UpdateStep::Downloading => "downloading",
        UpdateStep::Installing => "installing",
        UpdateStep::Failed => "failed",
    }
}

/// Крупная строка под линией и пояснение к ней.
fn words(step: UpdateStep, percent: Option<u8>, when: &str, reason: &str, offline: bool) -> (String, String) {
    let (title, text): (&str, &str) = match step {
        UpdateStep::Never => ("Ещё не проверяли", "Нажмите «Проверить», чтобы узнать, есть ли новая версия."),
        UpdateStep::Latest => return ("Последняя версия".into(), format!("Проверено {when}.")),
        UpdateStep::Checking => ("Проверяю…", "Смотрю, есть ли новая версия."),
        UpdateStep::Uncheckable if offline => ("Нет сети", "Проверить обновления сейчас нельзя. Повторите, когда сеть вернётся."),
        UpdateStep::Uncheckable => ("Не получилось проверить", reason),
        UpdateStep::Available => ("Есть новая версия", if offline { "Сейчас нет сети: обновить получится, когда она вернётся." } else { "" }),
        UpdateStep::Downloading => {
            let title = percent.map_or_else(|| "Скачиваю…".to_string(), |percent| format!("Скачиваю: {percent} %"));
            return (title, "Пока идёт загрузка, AIRoute работает как обычно.".into());
        }
        UpdateStep::Installing => ("Устанавливаю", "AIRoute перезапустится сам."),
        UpdateStep::Failed => ("Не получилось обновить", reason),
    };
    (title.into(), text.into())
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
        when.with(|when| words(step.get(), percent.get(), when, reason.as_deref().unwrap_or_default(), offline.get()))
    });
    let look = move || {
        if step.get() == UpdateStep::Failed {
            "warn"
        } else if found.get() {
            "new"
        } else {
            "plain"
        }
    };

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

    view! {
        <section class="panel upd" data-look=look data-step=move || step_name(step.get()) aria-label="Обновления">
            <div class="upd-map">
                <span class="node have" aria-hidden="true"></span>
                <Track step=step percent=percent />
                <Show when=move || found.get()
                    fallback=move || view! {
                        <Button disabled=Signal::derive(move || step.get() == UpdateStep::Checking) on:click=check>
                            {move || if step.get() == UpdateStep::Uncheckable { "Повторить" } else { "Проверить" }}
                        </Button>
                    }>
                    <span class="node next" aria-hidden="true" data-on=move || (step.get() == UpdateStep::Installing).then_some("true")></span>
                </Show>
            </div>
            <Show when=move || found.get()>
                <div class="upd-versions">
                    <span><b>{move || version.get()}</b><small>"установлена"</small></span>
                    <span><b>{move || new_version.get()}</b><small>"новая"</small></span>
                </div>
            </Show>
            <div class="upd-say">
                <Show when=move || !found.get()>
                    <b class="upd-now" aria-label=move || format!("Установлена версия {}", version.get())>{move || version.get()}</b>
                </Show>
                <div role="status">
                    <h3>{move || said.with(|(title, _)| title.clone())}</h3>
                    <Show when=move || said.with(|(_, text)| !text.is_empty())>
                        <p>{move || said.with(|(_, text)| text.clone())}</p>
                    </Show>
                </div>
            </div>
            <Show when=move || found.get()>
                <Show when=move || step.get() == UpdateStep::Available>
                    <Notes lines=notes />
                </Show>
                <Show when=move || matches!(step.get(), UpdateStep::Available | UpdateStep::Failed)>
                    <Button class="upd-go" disabled=offline on:click=move |_| store.update.start()>
                        {move || if step.get() == UpdateStep::Failed { "Повторить" } else { "Обновить" }}
                    </Button>
                </Show>
            </Show>
            <p class="source">"Новые версии берутся с GitHub и устанавливаются, только если подписаны автором."</p>
        </section>
    }
}
