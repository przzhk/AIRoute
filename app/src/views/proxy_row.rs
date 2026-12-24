//! Строка прокси в цепочке: выбор, название, состояние рабочего и действия.

use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::ipc::{api, host};
use crate::kit::format::country_name;
use crate::store::{St, Store};
use airoute_contract::{LinkPhase, ProxyView, State};
use leptos::html::Input;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Замер связи с прокси.
#[derive(Clone, Copy, PartialEq)]
pub enum Ping {
    Busy,
    Ms(u64),
    /// Связи нет.
    Dead,
}

/// Прокси и его место в цепочке.
#[derive(Clone, PartialEq)]
struct Link {
    proxy: ProxyView,
    index: usize,
    last: bool,
    /// Номер запасного; 0, если переход на запасные выключен или это рабочий прокси.
    spare: usize,
}

fn link_of(state: &State, id: &str) -> Option<Link> {
    let index = state.proxies.iter().position(|p| p.id == id)?;
    let proxy = state.proxies[index].clone();
    // номера запасных идут по списку, без того, что работает сейчас
    let spare = if state.failover && !proxy.active { state.proxies[..index].iter().filter(|p| !p.active).count() + 1 } else { 0 };
    Some(Link { last: index + 1 == state.proxies.len(), proxy, index, spare })
}

/// Часть строки; пустая, когда прокси уже убран, а строка ещё не успела.
fn part<T: Default + PartialEq + Send + Sync + 'static>(link: Memo<Option<Link>>, read: fn(&Link) -> T) -> Memo<T> {
    Memo::new(move |_| link.with(|link| link.as_ref().map(read).unwrap_or_default()))
}

fn phase_name(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Off => "off",
        LinkPhase::Starting => "starting",
        LinkPhase::Online => "online",
        LinkPhase::Checking => "checking",
        LinkPhase::Reconnecting => "reconnecting",
        LinkPhase::Offline => "offline",
        LinkPhase::Blocked => "blocked",
    }
}

/// Что сейчас с рабочим прокси: слова из состояния связи, а пока ждём — сколько до новой попытки.
#[component]
fn LinkLine() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let phase = st.pick(|s| s.link.phase);
    let next_try = st.pick(|s| s.link.next_try_at);
    let on_backup = st.pick(|s| s.link.on_backup);
    let country = st.pick(|s| s.country.clone());
    let left = store.clock.read(move || match (phase.get(), next_try.get()) {
        (LinkPhase::Reconnecting, Some(at)) => Some(((at as f64 - js_sys::Date::now()) / 1000.0).ceil().max(0.0) as u64),
        _ => None,
    });
    let words = move || {
        let named = |country: &str| if country.is_empty() { String::new() } else { format!("выход: {}", country_name(country)) };
        match phase.get() {
            LinkPhase::Online => ("good", "Работает", country.with(|c| named(c))),
            LinkPhase::Off => ("idle", "AIRoute выключен", String::new()),
            LinkPhase::Starting | LinkPhase::Checking => ("idle", "Проверяем связь", String::new()),
            LinkPhase::Reconnecting => {
                let wait = left.get().filter(|&s| s > 0);
                ("warn", "Не отвечает", wait.map_or_else(|| "пробуем снова".into(), |s| format!("снова попробуем через {s} с")))
            }
            LinkPhase::Offline => ("warn", "Нет подключения к сети", String::new()),
            LinkPhase::Blocked => ("danger", "Выход в закрытой стране", country.with(|c| country_name(c))),
        }
    };
    let stuck = Memo::new(move |_| matches!(phase.get(), LinkPhase::Reconnecting | LinkPhase::Offline));
    let retry = move |_| {
        spawn_local(async move {
            if let Err(error) = api::retry_link().await {
                store.toasts.error(error);
            }
        });
    };

    view! {
        <div class="px-state">
            <span>
                {move || {
                    let (tone, word, rest) = words();
                    view! {
                        <span class=format!("st st-{tone}")>{word}</span>
                        {(!rest.is_empty()).then(|| format!(", {rest}"))}
                    }
                }}
            </span>
            <Show when=move || stuck.get()>
                <Button size=Size::Small on:click=retry>"Проверить сейчас"</Button>
            </Show>
            <Show when=move || on_backup.get()>
                <span class="px-note">"Это запасной. Вернёмся к выбранному, когда он заработает."</span>
            </Show>
        </div>
    }
}

/// Поле нового названия. Enter и уход из поля сохраняют, Escape отменяет.
#[component]
fn NameInput(typed: RwSignal<Option<String>>, on_done: Callback<()>) -> impl IntoView {
    let node = NodeRef::<Input>::new();
    node.on_load(|input| {
        let _ = input.focus();
    });
    view! {
        <input class="input" aria-label="Название прокси" node_ref=node prop:value=move || typed.get().unwrap_or_default()
            on:input=move |e| typed.set(Some(event_target_value(&e))) on:blur=move |_| { on_done.try_run(()); }
            on:keydown=move |e| match e.key().as_str() {
                "Enter" => {
                    let _ = event_target::<web_sys::HtmlElement>(&e).blur();
                }
                "Escape" => typed.set(None),
                _ => {}
            } />
    }
}

#[component]
pub fn ProxyRow(id: String, #[prop(into)] ping: Signal<Option<Ping>>, on_ping: Callback<()>) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let id = StoredValue::new(id);
    let link = Memo::new(move |_| st.with(|s| id.with_value(|id| link_of(s, id))));
    let name = part(link, |l| l.proxy.name.clone());
    let display = part(link, |l| l.proxy.display.clone());
    let scheme = part(link, |l| l.proxy.scheme.to_uppercase());
    let active = part(link, |l| l.proxy.active);
    let incomplete = part(link, |l| l.proxy.incomplete);
    let index = part(link, |l| l.index);
    let last = part(link, |l| l.last);
    let spare = part(link, |l| l.spare);
    let phase = st.pick(|s| s.link.phase);
    let pinged = Memo::new(move |_| ping.get().is_some());

    // набираемое новое название; None, пока строка не переименовывается
    let typed = RwSignal::new(None::<String>);
    let renaming = Memo::new(move |_| typed.with(Option::is_some));
    let rename = Callback::new(move |()| {
        let Some(new) = typed.try_get_untracked().flatten() else { return };
        typed.set(None);
        if !new.trim().is_empty() && new != name.get_untracked() {
            store.start(api::update_proxy(id.get_value(), String::new(), new));
        }
    });

    let choose = move |_| {
        if !active.get_untracked() {
            store.start(api::set_active(id.get_value()));
        }
    };
    let shift = move |up| store.start(api::move_proxy(id.get_value(), up));
    let remove = move |_| {
        let (id, question) = (id.get_value(), format!("Удалить прокси «{}»?", name.get_untracked()));
        spawn_local(async move {
            if host::ask(question).await == Ok(true) {
                store.run(api::remove_proxy(id)).await;
            }
        });
    };
    let labelled = move |what: &'static str| move || format!("{what}: {}", name.get());

    view! {
        <li class=move || if active.get() { format!("px on {}", phase_name(phase.get())) } else { "px".into() }>
            <button type="button" class="node" aria-pressed=move || active.get().to_string() aria-label=move || format!("Использовать «{}»", name.get())
                title=move || if active.get() { "Этот прокси используется" } else { "Использовать этот прокси" } on:click=choose>
                {move || index.get() + 1}
            </button>
            <div class="grow">
                <Show when=move || renaming.get()
                    fallback=move || view! {
                        <div class="px-name">
                            <span class="px-title" title=move || name.get()>{move || name.get()}</span>
                            {move || {
                                let role = if active.get() {
                                    Some("используется".to_string())
                                } else {
                                    (spare.get() > 0).then(|| format!("запасной {}", spare.get()))
                                };
                                role.map(|role| view! { <span class="px-role">{role}</span> })
                            }}
                        </div>
                    }>
                    <NameInput typed=typed on_done=rename />
                </Show>
                <div class="px-addr mono" title=move || display.get()>{move || scheme.get()} " " {move || display.get()}</div>
                <Show when=move || active.get()>
                    <LinkLine />
                </Show>
                <Show when=move || incomplete.get()>
                    <div class="px-state warn">"Настройки загружены без пароля. Удалите этот прокси и добавьте заново."</div>
                </Show>
            </div>
            // место под замер есть только после проверки: без него названию достаётся больше
            <Show when=move || pinged.get()>
                <span class="pping" role="status">
                    {move || match ping.get() {
                        Some(Ping::Busy) => view! { <span class="spin"></span> }.into_any(),
                        Some(Ping::Dead) => view! { <span class="bad">"нет связи"</span> }.into_any(),
                        Some(Ping::Ms(ms)) => format!("{ms} мс").into_any(),
                        None => ().into_any(),
                    }}
                </span>
            </Show>
            <div class="icons">
                <button type="button" class="ib" title="Проверить связь" aria-label=labelled("Проверить связь") on:click=move |_| on_ping.run(())>
                    <Ico icon=Icon::GAUGE />
                </button>
                <button type="button" class="ib" title="Переименовать" aria-label=labelled("Переименовать")
                    on:click=move |_| typed.set(Some(name.get_untracked()))>
                    <Ico icon=Icon::PEN />
                </button>
                <button type="button" class="ib" title="Выше" aria-label=labelled("Выше") disabled=move || index.get() == 0 on:click=move |_| shift(true)>
                    <Ico icon=Icon::UP />
                </button>
                <button type="button" class="ib" title="Ниже" aria-label=labelled("Ниже") disabled=move || last.get() on:click=move |_| shift(false)>
                    <Ico icon=Icon::DOWN />
                </button>
                <button type="button" class="ib del" title="Удалить" aria-label=labelled("Удалить") on:click=remove>
                    <Ico icon=Icon::X />
                </button>
            </div>
        </li>
    }
}
