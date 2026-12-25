use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::ipc::api;
use crate::kit::list_traffic::{covers, split_addresses};
use crate::kit::verdict::{route_answer, Answer, Tone, Where};
use crate::store::{St, Store};
use airoute_contract::{Decision, RouteOf, State};
use leptos::ev::{FocusEvent, SubmitEvent};
use leptos::html::{Form, Input};
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::Node;

/// Пауза в наборе, после которой спрашиваем.
const PAUSE: Duration = Duration::from_millis(250);

type Reply = Result<RouteOf, String>;

/// Спрашивает программу, куда пойдёт набранный адрес, после паузы в наборе и после смены списков.
fn use_route(query: Memo<String>, st: St) -> Memo<Option<Reply>> {
    let seen = RwSignal::new(None::<(String, Reply)>);
    let lists = st.pick(|s| (s.domains.clone(), s.extra_domains.clone(), s.groups_on.clone(), s.presets_on.clone()));
    // номер последнего вопроса: ответы на прежние уже не нужны
    let asked = StoredValue::new(0u32);
    Effect::new(move |_| {
        let q = query.get();
        // именно читаем: непрочитанный Memo не считается и перемен не заметит
        lists.with(|_| ());
        let number = asked.get_value() + 1;
        asked.set_value(number);
        if q.is_empty() {
            seen.set(None);
            return;
        }
        let ask = move || {
            spawn_local(async move {
                let reply = api::route_of(q.clone()).await;
                if asked.try_get_value() == Some(number) {
                    seen.try_set(Some((q, reply)));
                }
            });
        };
        if let Ok(timer) = set_timeout_with_handle(ask, PAUSE) {
            on_cleanup(move || timer.clear());
        }
    });
    // ответ про другой текст не показываем
    Memo::new(move |_| seen.with(|seen| seen.as_ref().filter(|(q, _)| query.with(|now| q == now)).map(|(_, reply)| reply.clone())))
}

fn answer(route: &RouteOf, st: &State) -> Answer {
    let groups = st.groups.iter().map(|g| (g, st.groups_on.get(&g.id)));
    let presets = st.presets.iter().map(|g| (g, st.presets_on.get(&g.id)));
    let mut lists = groups.chain(presets);
    let off_list = (route.route == Decision::Direct)
        .then(|| lists.find(|(g, on)| *on != Some(&true) && g.domains.iter().any(|d| covers(d, &route.host))))
        .flatten()
        .map(|(g, _)| g.name.as_str());
    route_answer(route, Where { on: st.on, phase: st.link.phase, protect: st.guard.protect, off_list })
}

/// «Куда идёт адрес?»: набрали сайт — и сразу видно, через прокси он, напрямую или не открывается, и почему.
#[component]
pub fn RouteProbe() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let text = RwSignal::new(String::new());
    let entered = RwSignal::new(false);
    let open = RwSignal::new(false);
    let form = NodeRef::<Form>::new();
    let input = NodeRef::<Input>::new();
    let query = Memo::new(move |_| text.with(|t| t.trim().to_string()));
    let seen = use_route(query, st);
    let shown = Memo::new(move |_| match seen.get() {
        Some(Ok(route)) => Some((st.with(|s| answer(&route, s)), route.host)),
        _ => None,
    });
    // пока печатают начало адреса, не ругаемся: ошибка после точки или Enter
    let error = Memo::new(move |_| match seen.get() {
        Some(Err(error)) if entered.get() || query.with(|q| q.contains('.')) => Some(error),
        _ => None,
    });
    let host = move || shown.with(|a| a.as_ref().map(|(_, host)| host.clone()));
    let line = move || shown.with(|a| match a.as_ref().map(|(a, _)| a.tone) {
        Some(Tone::Good) => "way-line good",
        Some(Tone::Danger) => "way-line shut",
        _ => "way-line",
    });
    let title = move || shown.with(|a| a.as_ref().map(|(a, _)| a.title));
    let why = move || shown.with(|a| a.as_ref().map(|(a, _)| a.text.clone()));
    let addable = move || shown.with(|a| a.as_ref().is_some_and(|(a, _)| a.addable));
    let refocus = move || {
        if let Some(input) = input.get_untracked() {
            let _ = input.focus();
        }
    };
    let add = move |_| {
        // кнопка сейчас исчезнет, а ответ виден, пока фокус внутри поля
        refocus();
        let Some(host) = shown.with_untracked(|a| a.as_ref().map(|(_, host)| host.clone())) else { return };
        let mut list = split_addresses(&st.now().extra_domains);
        list.push(host);
        store.start(api::set_extra_domains(list.join("\n")));
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        entered.set(true);
        open.set(true);
    };
    let clear = move || {
        text.set(String::new());
        refocus();
    };
    let filled = Memo::new(move |_| text.with(|t| !t.is_empty()));
    // ответ лежит поверх списка, поэтому виден, только пока человек занят полем
    let away = move |event: FocusEvent| {
        // при уходе из раздела фокус пропадает вместе с полем, когда сигналов уже нет
        let Some(form) = form.try_get_untracked().flatten() else { return };
        let next = event.related_target().and_then(|t| t.dyn_into::<Node>().ok());
        if !form.contains(next.as_ref()) {
            open.try_set(false);
        }
    };

    view! {
        <form class="probe" node_ref=form on:submit=submit role="search" on:focusin=move |_| open.set(true) on:focusout=away
            on:keydown=move |e| if e.key() == "Escape" { clear() }>
            <label class="field">
                <Ico icon=Icon::SEARCH />
                <input
                    node_ref=input
                    prop:value=move || text.get()
                    on:input=move |event| {
                        text.set(event_target_value(&event));
                        entered.set(false);
                    }
                    aria-label="Куда идёт адрес?"
                    placeholder="Куда идёт адрес? Например, claude.ai"
                    spellcheck="false"
                    autocomplete="off"
                />
                <Show when=move || filled.get()>
                    <button type="button" class="ib" title="Очистить" aria-label="Очистить" on:click=move |_| clear()><Ico icon=Icon::X /></button>
                </Show>
            </label>
            <div role="status">
                <Show when=move || open.get() && shown.with(Option::is_some)>
                    <div class="answer" tabindex="-1">
                        <div class="way" aria-hidden="true"><Ico icon=Icon::COMPUTER /><span class=line></span><b class="mono">{host}</b></div>
                        <div class="said">
                            <div><h3>{title}</h3><p>{why}</p></div>
                            <Show when=addable>
                                <Button variant=Variant::Primary on:click=add><Ico icon=Icon::PLUS />"Пустить через прокси"</Button>
                            </Show>
                        </div>
                    </div>
                </Show>
                {move || error.get().filter(|_| open.get()).map(|error| view! { <div class="answer bad">{error}</div> })}
            </div>
        </form>
    }
}
