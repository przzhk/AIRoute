//! Прокси в списке: рабочий карточкой, запасной строкой. Действия у них общие и лежат в меню.

use super::reputation::ReputationLine;
use crate::components::button::{Button, Size, Variant};
use crate::components::flag::Flag;
use crate::components::ico::{Ico, Icon};
use crate::components::menu::Menu;
use crate::components::route::{use_exit, CountryNode};
use crate::ipc::{api, host};
use crate::kit::format::country_name;
use crate::server::RemoveFromServer;
use crate::store::{Ping, St, Store};
use airoute_contract::{LinkPhase, ProxyView, State};
use leptos::ev::{KeyboardEvent, SubmitEvent};
use leptos::html::Input;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::HtmlElement;

/// Прокси и куда его можно передвинуть среди запасных.
#[derive(Clone, PartialEq)]
struct Link {
    proxy: ProxyView,
    /// Сколько шагов по всему списку до соседнего запасного; рабочий между ними не считается.
    up: Option<usize>,
    down: Option<usize>,
}

fn link_of(state: &State, id: &str) -> Option<Link> {
    let index = state.proxies.iter().position(|p| p.id == id)?;
    let up = state.proxies[..index].iter().rev().position(|p| !p.active);
    let down = state.proxies[index + 1..].iter().position(|p| !p.active);
    Some(Link { proxy: state.proxies[index].clone(), up: up.map(|n| n + 1), down: down.map(|n| n + 1) })
}

/// Часть строки; пустая, когда прокси уже убран, а строка ещё не успела.
fn part<T: Default + PartialEq + Send + Sync + 'static>(link: Memo<Option<Link>>, read: fn(&Link) -> T) -> Memo<T> {
    Memo::new(move |_| link.with(|link| link.as_ref().map(read).unwrap_or_default()))
}

/// То, что известно и о карточке, и о строке.
#[derive(Clone, Copy)]
struct Entry {
    id: StoredValue<String>,
    link: Memo<Option<Link>>,
    name: Memo<String>,
    /// Набираемое название; None, пока прокси не переименовывают.
    typed: RwSignal<Option<String>>,
    store: Store,
}

fn use_entry(id: String) -> Entry {
    let st = St::get();
    let id = StoredValue::new(id);
    let link = Memo::new(move |_| st.with(|s| id.with_value(|id| link_of(s, id))));
    Entry { id, link, name: part(link, |l| l.proxy.name.clone()), typed: RwSignal::new(None), store: Store::get() }
}

impl Entry {
    fn address(self) -> Memo<String> {
        part(self.link, |l| format!("{} {}", l.proxy.scheme.to_uppercase(), l.proxy.display))
    }

    fn ping(self) -> Memo<Option<Ping>> {
        Memo::new(move |_| self.id.with_value(|id| self.store.pings.of(id)))
    }

    /// Порядок меняет сама программа, по одному шагу: рабочий прокси перешагиваем вместе с соседом.
    fn shift(self, up: bool, steps: usize) {
        spawn_local(async move {
            for _ in 0..steps {
                if self.store.run(api::move_proxy(self.id.get_value(), up)).await.is_none() {
                    return;
                }
            }
        });
    }

    fn remove(self) {
        let (id, question) = (self.id.get_value(), format!("Удалить прокси «{}»?", self.name.get_untracked()));
        spawn_local(async move {
            if host::ask(question).await == Ok(true) {
                self.store.run(api::remove_proxy(id)).await;
            }
        });
    }

    fn rename(self) {
        let Some(new) = self.typed.try_update(Option::take).flatten() else { return };
        if !new.trim().is_empty() && new != self.name.get_untracked() {
            self.store.start(api::update_proxy(self.id.get_value(), String::new(), new));
        }
    }
}

#[component]
fn Actions(entry: Entry) -> impl IntoView {
    let label = Signal::derive(move || format!("Действия: {}", entry.name.get()));
    let (up, down) = (part(entry.link, |l| l.up), part(entry.link, |l| l.down));
    // рабочий стоит отдельно, места в очереди у него нет
    let spare = part(entry.link, |l| !l.proxy.active);
    let ask = move |_| entry.store.pings.ask(entry.id.get_value(), Some(entry.store.toasts));
    let step = move |up: bool, steps: Memo<Option<usize>>| {
        if let Some(steps) = steps.get_untracked() {
            entry.shift(up, steps);
        }
    };
    view! {
        <Menu label=label class="ib" name=label face=|| view! { <Ico icon=Icon::DOTS /> }>
            <button type="button" role="menuitem" on:click=ask><Ico icon=Icon::REFRESH />"Проверить"</button>
            <button type="button" role="menuitem" on:click=move |_| entry.typed.set(Some(entry.name.get_untracked()))><Ico icon=Icon::PEN />"Переименовать"</button>
            <Show when=move || spare.get()>
                <button type="button" role="menuitem" disabled=move || up.get().is_none() on:click=move |_| step(true, up)><Ico icon=Icon::ARROW_UP />"Выше"</button>
                <button type="button" role="menuitem" disabled=move || down.get().is_none() on:click=move |_| step(false, down)><Ico icon=Icon::ARROW_DOWN />"Ниже"</button>
            </Show>
            <hr />
            <RemoveFromServer id=entry.id />
            <button type="button" role="menuitem" class="bad" on:click=move |_| entry.remove()><Ico icon=Icon::TRASH />"Удалить"</button>
        </Menu>
    }
}

/// Новое название на месте старого. Enter сохраняет, Escape отменяет.
#[component]
fn Rename(entry: Entry) -> impl IntoView {
    let node = NodeRef::<Input>::new();
    node.on_load(|input| {
        // после кадра: закрывшееся меню сначала возвращает фокус своей кнопке
        request_animation_frame(move || {
            let _ = input.focus();
            input.select();
        });
    });
    // форма уходит вместе с фокусом: вернуть его кнопке «⋯» той же строки
    let back = move || {
        let row = node.get_untracked().and_then(|input| input.closest("li, section").ok().flatten());
        let Some(row) = row else { return };
        // после кадра: строка уже без формы
        request_animation_frame(move || {
            let dots = row.query_selector("[aria-haspopup=menu]").ok().flatten();
            if let Some(dots) = dots.and_then(|dots| dots.dyn_into::<HtmlElement>().ok()) {
                let _ = dots.focus();
            }
        });
    };
    let save = move |e: SubmitEvent| {
        e.prevent_default();
        back();
        entry.rename();
    };
    let drop_typed = move || {
        back();
        entry.typed.set(None);
    };
    let cancel = move |e: KeyboardEvent| {
        if e.key() == "Escape" {
            drop_typed();
        }
    };
    view! {
        <form class="edit" on:submit=save on:keydown=cancel>
            <label class="field">
                <input aria-label="Название прокси" node_ref=node prop:value=move || entry.typed.get().unwrap_or_default()
                    on:input=move |e| entry.typed.set(Some(event_target_value(&e))) />
            </label>
            <Button kind="submit" variant=Variant::Primary>"Сохранить"</Button>
            <Button variant=Variant::Ghost on:click=move |_| drop_typed()>"Отмена"</Button>
        </form>
    }
}

/// Загружен из файла без пароля: работать не будет, и сказать об этом надо сразу.
#[component]
fn Incomplete(entry: Entry) -> impl IntoView {
    let incomplete = part(entry.link, |l| l.proxy.incomplete);
    view! {
        <Show when=move || incomplete.get()>
            <p class="why warn">"Загружен без пароля: удалите и добавьте заново"</p>
        </Show>
    }
}

#[component]
pub fn NowCard(
    id: String,
    /// Открыт ли лист репутации: сам он живёт вне карточки.
    reputation: RwSignal<bool>,
) -> impl IntoView {
    let entry = use_entry(id);
    let st = St::get();
    let phase = st.pick(|s| s.link.phase);
    let protect = st.pick(|s| s.guard.protect);
    let country = use_exit();
    let latency = entry.store.latency;
    let ping = entry.ping();
    let address = entry.address();
    let home = st.pick(|s| s.proxies.iter().find(|p| Some(&p.id) == s.home.as_ref()).map(|p| p.name.clone()));
    let lost = Memo::new(move |_| matches!(phase.get(), LinkPhase::Reconnecting | LinkPhase::Offline));
    let place = Memo::new(move |_| match phase.get() {
        LinkPhase::Reconnecting => "Не отвечает".into(),
        LinkPhase::Offline => "Нет интернета".into(),
        LinkPhase::Blocked if protect.get() => format!("{}: ИИ-сервисы закрыты", country.with(|c| country_name(c))),
        LinkPhase::Blocked => format!("{}: закрытая страна", country.with(|c| country_name(c))),
        _ => home.get().map_or_else(|| country.with(|c| country_name(c)), |home| format!("Временно вместо «{home}»")),
    });
    // пока всё работает, число берётся с графика; иначе — из разовой проверки
    let ms = Memo::new(move |_| {
        let live = latency.with(|points| points.last().and_then(|p| p.1)).filter(|_| phase.get() == LinkPhase::Online);
        live.or(match ping.get() {
            Some(Ping::Ok(ms)) => Some(ms),
            _ => None,
        })
    });
    let bad = move || matches!(phase.get(), LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked);
    let renaming = Memo::new(move |_| entry.typed.with(Option::is_some));
    view! {
        <section class="now-card" class:tint=move || lost.get() aria-label="Сейчас работает">
            <CountryNode phase=phase />
            <div>
                <Show when=move || renaming.get() fallback=move || view! { <h2 title=move || entry.name.get()>{move || entry.name.get()}</h2> }>
                    <Rename entry=entry />
                </Show>
                <Show when=move || place.with(|p| !p.is_empty())><p class:bad=bad>{move || place.get()}</p></Show>
                <p class="mono muted" title=move || address.get()>{move || address.get()}</p>
                <Incomplete entry=entry />
                <ReputationLine open=reputation />
            </div>
            <span class="num-big">
                {move || match (ping.get(), ms.get()) {
                    (Some(Ping::Waiting), _) => view! { <Ico icon=Icon::WAIT class="spin" /> }.into_any(),
                    (_, Some(ms)) => format!("{ms} мс").into_any(),
                    _ => ().into_any(),
                }}
            </span>
            <Actions entry=entry />
        </section>
    }
}

#[component]
pub fn SpareRow(id: String) -> impl IntoView {
    let entry = use_entry(id);
    let store = entry.store;
    let country = Signal::derive(move || entry.id.with_value(|id| store.countries.of(id)).unwrap_or_default());
    let ping = entry.ping();
    let address = entry.address();
    let renaming = Memo::new(move |_| entry.typed.with(Option::is_some));
    let choose = move |_| store.start(api::set_active(entry.id.get_value()));
    view! {
        <li class="row" class:editing=move || renaming.get()>
            <Flag code=country size=40 />
            <Show when=move || renaming.get() fallback=move || view! {
                <div class="who">
                    <strong title=move || entry.name.get()>{move || entry.name.get()}</strong>
                    <span class="mono muted clip" title=move || address.get()>{move || address.get()}</span>
                    <Incomplete entry=entry />
                </div>
                <span class="muted">{move || country.with(|c| country_name(c))}</span>
                <span class="lat-n" class:bad=move || matches!(ping.get(), Some(Ping::Failed(_))) role="status">
                    {move || match ping.get() {
                        Some(Ping::Waiting) => view! { <Ico icon=Icon::WAIT class="small spin" /> }.into_any(),
                        Some(Ping::Ok(ms)) => format!("{ms} мс").into_any(),
                        Some(Ping::Failed(_)) => "Не отвечает".into_any(),
                        None => ().into_any(),
                    }}
                </span>
                <Button size=Size::Small on:click=choose attr:aria-label=move || format!("Выбрать «{}»", entry.name.get())>"Выбрать"</Button>
                <Actions entry=entry />
            }>
                <Rename entry=entry />
            </Show>
        </li>
    }
}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;
    use crate::demo::scenario::scenario;

    #[test]
    fn a_spare_steps_over_the_working_proxy() {
        let mut state = scenario(|_| None, 0).state;
        let moves = |state: &State, id| link_of(state, id).map(|l| (l.up, l.down));
        assert_eq!(moves(&state, "p2"), Some((None, Some(1))));
        assert_eq!(moves(&state, "p3"), Some((Some(1), None)));
        state.proxies.swap(0, 1);
        // теперь рабочий p1 стоит между p2 и p3
        assert_eq!(moves(&state, "p2"), Some((None, Some(2))));
        assert_eq!(moves(&state, "p3"), Some((Some(2), None)));
        assert_eq!(moves(&state, "нет"), None);
    }
}
