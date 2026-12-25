//! Адреса и сайты: что входит в список, что через него прошло, и свои адреса.

use crate::components::button::{Button, Variant};
use crate::ipc::api;
use crate::kit::format::fmt_bytes;
use crate::store::Store;
use airoute_contract::HostStat;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Сколько сайтов видно, пока список свёрнут.
const FIRST_SITES: usize = 5;

/// «Показать все N» под длинным списком.
#[component]
fn ShowAll(all: RwSignal<bool>, total: Memo<usize>) -> impl IntoView {
    view! {
        <button type="button" class="link" aria-expanded=move || all.get().to_string() on:click=move |_| all.update(|a| *a = !*a)>
            {move || if all.get() { "Свернуть".to_string() } else { format!("Показать все {}", total.get()) }}
        </button>
    }
}

/// Адреса списка: нужны редко, поэтому открываются по нажатию.
#[component]
pub fn Addresses(domains: Memo<Vec<String>>) -> impl IntoView {
    let shown = RwSignal::new(false);
    let total = Memo::new(move |_| domains.with(Vec::len));
    view! {
        <Show when=move || { total.get() > 0 }>
            <div>
                <button type="button" class="link" aria-expanded=move || shown.get().to_string() on:click=move |_| shown.update(|s| *s = !*s)>
                    {move || if shown.get() { "Скрыть адреса".to_string() } else { format!("Адреса списка: {}", total.get()) }}
                </button>
            </div>
            <Show when=move || shown.get()>
                <p class="addresses mono">{move || domains.with(|d| d.join(", "))}</p>
            </Show>
        </Show>
    }
}

/// Строка таблицы сайтов. Живёт, пока сайт в списке: цифры меняются на месте.
#[component]
fn SiteRow(site: Memo<HostStat>) -> impl IntoView {
    let host = site.with_untracked(|s| s.host.clone());
    let errors = Memo::new(move |_| site.with(|s| s.errors));
    let bytes = move || site.with(|s| s.up + s.down);
    view! {
        <tr>
            <th scope="row" title=host.clone()>
                <span class="mono clip">{host.clone()}</span>
                {move || Some(errors.get()).filter(|e| *e > 0).map(|e| view! { <small class="bad">"ошибок: "{e}</small> })}
            </th>
            <td class="n">{move || fmt_bytes(bytes())}</td>
            <td class="n">{move || site.with(|s| s.conns)}</td>
        </tr>
    }
}

#[component]
pub fn SiteTable(hosts: Memo<Vec<HostStat>>) -> impl IntoView {
    let all = RwSignal::new(false);
    let total = Memo::new(move |_| hosts.with(Vec::len));
    let shown = move || {
        let first = if all.get() { usize::MAX } else { FIRST_SITES };
        hosts.with(|h| h.iter().take(first).map(|h| h.host.clone()).collect::<Vec<_>>())
    };
    let row = move |host: String| {
        let site = Memo::new(move |last: Option<&HostStat>| {
            hosts
                .with(|h| h.iter().find(|s| s.host == host).cloned())
                // сайт ушёл из списка: строка доживает со старыми цифрами
                .unwrap_or_else(|| last.cloned().unwrap_or_default())
        });
        view! { <SiteRow site=site /> }
    };
    view! {
        <table>
            <thead><tr><th scope="col" class="wide">"Сайт"</th><th scope="col" class="n">"Трафик"</th><th scope="col" class="n">"Соединений"</th></tr></thead>
            <tbody>
                <For each=shown key=Clone::clone children=row />
            </tbody>
        </table>
        <Show when=move || { total.get() > FIRST_SITES }>
            <ShowAll all=all total=total />
        </Show>
    }
}

/// Форма своих адресов. Проверяет их сама программа и говорит, что пропустила: это остаётся под полем, пока его не правят.
#[component]
pub fn OwnAddresses(saved: Memo<String>) -> impl IntoView {
    let store = Store::get();
    // None — поле показывает то, что сохранено: программа приводит адреса к своему виду
    let draft = RwSignal::new(None::<String>);
    let skipped = RwSignal::new(None::<String>);
    let busy = RwSignal::new(false);
    let text = Memo::new(move |_| draft.get().unwrap_or_else(|| saved.get()));
    let save = move |event: SubmitEvent| {
        event.prevent_default();
        busy.set(true);
        let typed = text.get_untracked();
        spawn_local(async move {
            match api::set_extra_domains(typed).await {
                Ok(mut applied) => {
                    // сообщение у этой команды одно — что пропущено: оно стоит под полем, а не всплывает
                    let bad = std::mem::take(&mut applied.msgs).pop();
                    store.toasts.reply(store.app, &applied);
                    if bad.is_none() && applied.errors.is_empty() {
                        store.toasts.ok("Свои адреса сохранены");
                    }
                    skipped.try_set(bad);
                    draft.try_set(None);
                }
                Err(error) => store.toasts.error(error),
            }
            busy.try_set(false);
        });
    };
    view! {
        <form class="pf" on:submit=save>
            <label class="lbl">
                "По одному в строке, поддомены подойдут сами"
                <textarea class="mono" prop:value=move || text.get() placeholder="example.com" spellcheck="false"
                    on:input=move |event| {
                        draft.set(Some(event_target_value(&event)));
                        skipped.set(None);
                    }></textarea>
            </label>
            {move || skipped.get().map(|text| view! { <p class="warn" role="status">{text}</p> })}
            <div class="btns">
                <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || text.with(|t| saved.with(|s| t == s)))>"Сохранить"</Button>
            </div>
        </form>
    }
}
