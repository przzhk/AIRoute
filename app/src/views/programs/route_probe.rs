use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::ipc::api;
use crate::kit::list_traffic::{covers, split_addresses};
use crate::kit::verdict::{route_answer, Answer, Where};
use crate::store::{St, Store};
use airoute_contract::{Decision, RouteOf, State};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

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
    let list = lists.clone().find(|(g, _)| route.group.as_ref() == Some(&g.id)).map(|(g, _)| g.name.as_str());
    let off_list = (route.route == Decision::Direct)
        .then(|| lists.find(|(g, on)| *on != Some(&true) && g.domains.iter().any(|d| covers(d, &route.host))))
        .flatten()
        .map(|(g, _)| g.name.as_str());
    route_answer(route, Where { on: st.on, phase: st.link.phase, list, off_list })
}

/// «Куда идёт адрес?»: набрали сайт — и сразу видно, через прокси он, напрямую или не открывается, и почему.
#[component]
pub fn RouteProbe() -> impl IntoView {
    let store = Store::get();
    let st = St::get();
    let text = RwSignal::new(String::new());
    let entered = RwSignal::new(false);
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
    let tone = move || shown.with(|a| a.as_ref().map(|(a, _)| format!("st st-{}", a.tone.name())));
    let title = move || shown.with(|a| a.as_ref().map(|(a, _)| a.title));
    let why = move || shown.with(|a| a.as_ref().map(|(a, _)| a.text.clone()));
    let addable = move || shown.with(|a| a.as_ref().is_some_and(|(a, _)| a.addable));
    let add = move |_| {
        let Some(host) = shown.with_untracked(|a| a.as_ref().map(|(_, host)| host.clone())) else { return };
        let mut list = split_addresses(&st.now().extra_domains);
        list.push(host);
        store.start(api::set_extra_domains(list.join("\n")));
    };
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        entered.set(true);
    };

    view! {
        <form class="probe" on:submit=submit role="search">
            <label class="probe-field">
                <Ico icon=Icon::SEARCH />
                <input
                    class="input"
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
            </label>
            <div role="status">
                <Show when=move || shown.with(Option::is_some)>
                    <div class="probe-answer">
                        <p><b class=tone>{title}</b>" "<span class="mono probe-host" title=host>{host}</span></p>
                        <p class="why">{why}</p>
                        <Show when=addable>
                            <Button size=Size::Small on:click=add>"Добавить в свои адреса"</Button>
                        </Show>
                    </div>
                </Show>
                {move || error.get().map(|error| view! { <p class="probe-answer bad">{error}</p> })}
            </div>
        </form>
    }
}
