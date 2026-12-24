//! Адреса и сайты: что входит в список, что через него прошло, и свои адреса.

use super::programs::block::Block;
use crate::components::button::Button;
use crate::components::panel::Panel;
use crate::ipc::api;
use crate::kit::format::fmt_bytes;
use crate::store::Store;
use airoute_contract::HostStat;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Сколько адресов и сайтов видно, пока список свёрнут.
const FIRST_DOMAINS: usize = 12;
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

#[component]
pub fn Addresses(domains: Memo<Vec<String>>) -> impl IntoView {
    let all = RwSignal::new(false);
    let total = Memo::new(move |_| domains.with(Vec::len));
    let shown = move || {
        let first = if all.get() { usize::MAX } else { FIRST_DOMAINS };
        domains.with(|d| d.iter().take(first).cloned().collect::<Vec<_>>())
    };
    view! {
        <Block title="Адреса">
            <ul class="domains">
                <For each=shown key=Clone::clone let:domain>
                    <li class="mono">{domain}</li>
                </For>
            </ul>
            <Show when=move || { total.get() > FIRST_DOMAINS }>
                <ShowAll all=all total=total />
            </Show>
        </Block>
    }
}

/// Строка таблицы сайтов. Живёт, пока сайт в списке: цифры меняются на месте.
#[component]
fn SiteRow(site: Memo<HostStat>, max: Memo<u64>) -> impl IntoView {
    let host = site.with_untracked(|s| s.host.clone());
    let errors = Memo::new(move |_| site.with(|s| s.errors));
    let bytes = move || site.with(|s| s.up + s.down);
    let share = move || format!("scaleX({})", f64::max(0.01, bytes() as f64 / max.get() as f64));
    view! {
        <tr>
            <td>
                <span class="host">
                    <span class="mono clip" title=host.clone()>{host.clone()}</span>
                    {move || Some(errors.get()).filter(|e| *e > 0).map(|e| view! { <span class="bad">"ошибок: "{e}</span> })}
                </span>
                <span class="bar" style:transform=share></span>
            </td>
            <td class="n">{move || fmt_bytes(bytes())}</td>
            <td class="n">{move || site.with(|s| s.conns)}</td>
        </tr>
    }
}

#[component]
pub fn SiteTable(hosts: Memo<Vec<HostStat>>) -> impl IntoView {
    let all = RwSignal::new(false);
    let total = Memo::new(move |_| hosts.with(Vec::len));
    let max = Memo::new(move |_| hosts.with(|h| h.iter().map(|h| h.up + h.down).max().unwrap_or(0).max(1)));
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
        view! { <SiteRow site=site max=max /> }
    };
    view! {
        <table class="sites">
            <thead><tr><th>"Сайт"</th><th class="n">"Трафик"</th><th class="n">"Соединений"</th></tr></thead>
            <tbody>
                <For each=shown key=Clone::clone children=row />
            </tbody>
        </table>
        <Show when=move || { total.get() > FIRST_SITES }>
            <ShowAll all=all total=total />
        </Show>
    }
}

/// Свои адреса. Проверяет их сама программа и говорит, что пропустила: это остаётся под полем, пока его не правят.
#[component]
pub fn OwnAddresses(saved: Memo<String>, hosts: Memo<Vec<HostStat>>) -> impl IntoView {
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
                Ok(applied) => {
                    store.app.publish(applied.state);
                    let bad = applied.msgs.into_iter().find(|m| m.to_lowercase().contains("не похоже"));
                    if bad.is_none() {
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
        <Panel pad=true>
            <form on:submit=save>
                <label class="field">
                    <span>"По одному на строку. Поддомены идут вместе с адресом"</span>
                    <textarea
                        class="input mono"
                        rows="3"
                        prop:value=move || text.get()
                        placeholder="example.com"
                        spellcheck="false"
                        on:input=move |event| {
                            draft.set(Some(event_target_value(&event)));
                            skipped.set(None);
                        }
                    ></textarea>
                </label>
                <div class="own-foot">
                    <p class="warn" role="status">{skipped}</p>
                    <Button kind="submit" busy=busy disabled=Signal::derive(move || text.with(|t| saved.with(|s| t == s)))>"Сохранить список"</Button>
                </div>
            </form>
            <Show when=move || hosts.with(|h| !h.is_empty())>
                <SiteTable hosts=hosts />
            </Show>
        </Panel>
    }
}
