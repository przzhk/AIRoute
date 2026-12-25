//! Ответ под маршрутом. Спокойно — выбор прокси, проверка и скорость; беда — причина и кнопки, которые её решают.

use crate::components::button::{Button, Variant};
use crate::components::check_list::CheckList;
use crate::components::ico::{Ico, Icon};
use crate::components::proxy_pick::{Face, ProxyPick};
use crate::components::route::power::Power;
use crate::components::route::stations::open_routed;
use crate::components::route::words::{explain, next_try, restart_line, Facts};
use crate::components::tooltip::{Side, Tooltip};
use crate::ipc::api;
use crate::kit::format::fmt_speed;
use crate::store::{Checks, St, Store};
use airoute_contract::{AppId, LinkPhase, State};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Какие кнопки сейчас нужны.
#[derive(Clone, Copy, PartialEq)]
enum Need {
    Nothing,
    Cancel,
    Calm,
    /// Работает запасной.
    Backup,
    Trouble,
}

fn need(state: &State) -> Need {
    match state.link.phase {
        LinkPhase::Off => Need::Nothing,
        LinkPhase::Starting => Need::Cancel,
        LinkPhase::Online if state.home.is_some() => Need::Backup,
        LinkPhase::Online | LinkPhase::Checking => Need::Calm,
        LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked => Need::Trouble,
    }
}

fn name_of<'a>(state: &'a State, id: Option<&String>) -> Option<&'a str> {
    state.proxies.iter().find(|p| Some(&p.id) == id).map(|p| p.name.as_str())
}

fn words(state: &State) -> String {
    let open: Vec<&str> = open_routed(state).map(|(_, name)| name).collect();
    explain(&Facts {
        phase: state.link.phase,
        reason: &state.link.reason,
        proxy: name_of(state, state.active.as_ref()).unwrap_or_default(),
        home: name_of(state, state.home.as_ref()),
        released: state.guard.released,
        protect: state.guard.protect,
        open: &open,
    })
}

/// «Проверить снова»: программа пробует прокси, не дожидаясь своей очереди.
pub fn use_retry() -> (RwSignal<bool>, impl Fn() + Copy + Send + Sync) {
    let store = Store::get();
    let trying = RwSignal::new(false);
    let retry = move || {
        trying.set(true);
        spawn_local(async move {
            if let Err(e) = api::retry_link().await {
                store.toasts.error(e);
            }
            trying.try_set(false);
        });
    };
    (trying, retry)
}

/// Сколько секунд до следующей попытки.
pub fn use_countdown() -> Memo<Option<i64>> {
    let at = St::get().pick(|s| s.link.next_try_at.filter(|_| s.link.phase == LinkPhase::Reconnecting));
    Store::get().clock.read(move || at.get().map(|at| ((at as f64 - js_sys::Date::now()) / 1000.0).ceil().max(0.0) as i64))
}

#[component]
fn Calm(checks: Checks, on_add: Callback<()>) -> impl IntoView {
    let speed = Store::get().speed;
    let proxy = St::get().pick(|s| s.active.clone());
    let measured = Memo::new(move |_| proxy.with(|id| speed.of(id.as_deref())).map(|mbit| format!("{} Мбит/с", fmt_speed(mbit))));
    view! {
        <ProxyPick face=Face::Active on_add=on_add />
        <Button busy=checks.checking on:click=move |_| spawn_local(async move { drop(checks.run().await) })><Ico icon=Icon::REFRESH />"Проверить"</Button>
        <Button busy=speed.measuring on:click=move |_| speed.measure(proxy.get_untracked().unwrap_or_default())
            attr:title=move || measured.with(Option::is_some).then_some("Последний замер. Нажмите, чтобы измерить снова")>
            <Ico icon=Icon::GAUGE />
            {move || measured.get().unwrap_or_else(|| "Измерить скорость".into())}
        </Button>
    }
}

#[component]
fn Backup(on_add: Callback<()>) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let home = st.pick(|s| s.home.clone());
    let name = st.pick(|s| name_of(s, s.home.as_ref()).unwrap_or_default().to_string());
    let back = move |_| {
        if let Some(id) = home.get_untracked() {
            store.start(api::set_active(id));
        }
    };
    view! {
        <ProxyPick face=Face::Active on_add=on_add />
        <Button on:click=back><Ico icon=Icon::SWAP /><span class="clip">"Вернуть «"{name}"»"</span></Button>
    }
}

#[component]
fn Trouble(on_add: Callback<()>) -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let (trying, retry) = use_retry();
    let offline = st.pick(|s| s.link.phase == LinkPhase::Offline);
    // в закрытой стране повтор не поможет: нужен другой прокси, если он есть
    let switch_first = st.pick(|s| s.link.phase == LinkPhase::Blocked && s.proxies.len() > 1);
    let frozen = st.pick(|s| !s.guard.frozen.is_empty());
    let look = Signal::derive(move || if switch_first.get() { Variant::Default } else { Variant::Primary });
    let again = move || view! { <Button variant=look busy=trying on:click=move |_| retry()><Ico icon=Icon::REFRESH />"Проверить снова"</Button> };
    let other = move || view! { <ProxyPick face=Face::Other primary=switch_first on_add=on_add /> };
    view! {
        {move || if switch_first.get() { (other().into_any(), again().into_any()) } else { (again().into_any(), (!offline.get()).then(other).into_any()) }}
        <Show when=move || frozen.get()>
            <Tooltip label="Программы продолжат работу, но ИИ-сервисы останутся закрыты" side=Side::Bottom>
                <Button on:click=move |_| store.start(api::release_frozen())>"Разморозить"</Button>
            </Tooltip>
        </Show>
    }
}

#[component]
pub fn Answer(phase: Memo<LinkPhase>, power: Power, on_add: Callback<()>) -> impl IntoView {
    let st = St::get();
    let checks = Checks::new();
    let need = st.pick(need);
    let text = st.pick(words);
    let restart = st.pick(|s| {
        let named = |id: &AppId| s.apps.iter().find(|a| a.id == *id).map(|a| a.name.as_str());
        restart_line(&s.stale.iter().filter_map(named).collect::<Vec<_>>(), s.stale.contains(&AppId::ChatGpt))
    });
    let left = use_countdown();
    let alarm = Memo::new(move |_| need.get() == Need::Trouble);

    // ответ проверки относится к этому прокси и к этой связи
    let about = st.pick(|s| (s.link.phase, s.active.clone()));
    Effect::new(move |_| {
        about.with(|_| ());
        checks.clear();
    });
    let items = Signal::derive(move || checks.last.with(|c| c.as_ref().map(|c| c.items.clone()).unwrap_or_default()));
    let checked = Memo::new(move |_| phase.get() == LinkPhase::Online && (checks.checking.get() || checks.last.with(Option::is_some)));

    view! {
        <div class="slot" role=move || alarm.get().then_some("alert")>
            <Show when=move || checked.get() fallback=move || view! {
                <Show when=move || text.with(|t| !t.is_empty())>
                    <p>
                        {move || text.get()}
                        // отсчёт читается с экрана один раз, а не каждую секунду
                        {move || next_try(phase.get(), left.get()).map(|next| view! { <span aria-hidden="true">". "{next}</span> })}
                    </p>
                </Show>
            }>
                <CheckList items=items waiting=checks.checking />
            </Show>
            {move || restart.get().map(|line| view! { <p class="warn" role="status">{line}</p> })}
            <div class="btns">
                {move || match need.get() {
                    Need::Nothing => ().into_any(),
                    Need::Cancel => view! { <Button on:click=move |_| power.flip()>"Отменить"</Button> }.into_any(),
                    Need::Calm => view! { <Calm checks=checks on_add=on_add /> }.into_any(),
                    Need::Backup => view! { <Backup on_add=on_add /> }.into_any(),
                    Need::Trouble => view! { <Trouble on_add=on_add /> }.into_any(),
                }}
            </div>
        </div>
    }
}
