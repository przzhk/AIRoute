//! Меню разделов слева: пункты, лаймовая отметка на текущем, раскрытие.

use super::rail_state::RailState;
use super::section::Section;
use super::Tab;
use crate::components::ico::{Ico, Icon};
use crate::components::mark::Mark;
use crate::components::tooltip::Tooltip;
use crate::kit::rail_keys::rail_step;
use leptos::ev::KeyboardEvent;
use leptos::html::Nav;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement, ResizeObserver};

/// Высота пункта меню, px.
const ROW: i32 = 44;

/// Где стоят пункты разделов: по этим местам ездит лаймовая отметка.
#[derive(Clone, Default)]
struct Places {
    tops: Vec<i32>,
    height: i32,
    /// Пункты сдвинула высота окна: отметка встаёт следом сразу, без хода. Снимается, когда выбирают другой раздел.
    resized: bool,
}

fn elements(root: &Element, selector: &str) -> Vec<HtmlElement> {
    let Ok(found) = root.query_selector_all(selector) else { return vec![] };
    (0..found.length()).filter_map(|i| found.get(i)?.dyn_into().ok()).collect()
}

/// Измеряет заново, когда меню раскрыли, появилось обновление или изменилась высота окна.
fn use_places(nav: NodeRef<Nav>, update: Memo<Option<String>>, open: RwSignal<bool>) -> RwSignal<Places> {
    let places = RwSignal::new(Places::default());
    Effect::new(move |_| {
        update.with(|_| ());
        open.track();
        let Some(root) = nav.get() else { return };
        let measure = {
            let root = root.clone();
            let mut height = None;
            move || {
                let tops = elements(&root, "[data-section]").iter().map(HtmlElement::offset_top).collect();
                let now = root.client_height();
                let resized = height.replace(now).is_some_and(|was| was != now);
                places.try_set(Places { tops, height: now, resized });
            }
        };
        // наблюдатель зовут сразу после подписки, когда меню уже перестроено, и до отрисовки
        let callback = Closure::<dyn FnMut()>::new(measure);
        let Ok(observer) = ResizeObserver::new(callback.as_ref().unchecked_ref()) else { return };
        observer.observe(&root);
        let held = StoredValue::new_local((observer, callback));
        on_cleanup(move || held.with_value(|(observer, _)| observer.disconnect()));
    });
    places
}

#[component]
fn Item(tab: Tab, section: Section, open: RwSignal<bool>, update: Memo<Option<String>>) -> impl IntoView {
    let label = tab.label();
    let current = Memo::new(move |_| section.tab.get() == tab);
    // о новой версии говорит пункт настроек
    let mark = Memo::new(move |_| update.get().filter(|_| tab == Tab::Settings));
    view! {
        <Tooltip label=label hint=format!("Ctrl+{}", tab.index() + 1) disabled=open>
            <button type="button" class="rail-item" data-section=tab.id() aria-current=move || current.get().then_some("page")
                aria-label=move || mark.with(|v| v.as_ref().map(|version| format!("{label}: есть версия {version}")))
                tabindex=move || if current.get() { "0" } else { "-1" } on:click=move |e| section.go(tab, e.detail() > 0)>
                <Ico icon=tab.icon() />
                <span class="rail-label">{label}</span>
                <Show when=move || mark.with(Option::is_some)>
                    <b class="rail-badge"></b>
                </Show>
            </button>
        </Tooltip>
    }
}

/// Копия пунктов чернилами поверх лаймового листа, обрезанного по текущему пункту: пока отметка едет,
/// значки перекрашиваются ровно по её краю, а не вспыхивают.
#[component]
fn Highlight(section: Section, places: RwSignal<Places>, update: Memo<Option<String>>) -> impl IntoView {
    Effect::watch(
        move || section.tab.get(),
        move |_, _, _| {
            if places.with_untracked(|p| p.resized) {
                places.update(|p| p.resized = false);
            }
        },
        false,
    );
    let measured = Memo::new(move |_| places.with(|p| !p.tops.is_empty()));
    let clip = move || {
        places.with(|p| match p.tops.get(section.tab.get().index()) {
            Some(top) => format!("inset({top}px calc(100% - 10px - var(--item-w)) {}px 10px round 12px)", p.height - top - ROW),
            None => "inset(0 0 100% 0)".to_string(),
        })
    };
    view! {
        <div class="rail-active" aria-hidden="true"
            data-instant=move || (section.instant.get() || places.with(|p| p.resized)).then_some("true") style:clip-path=clip>
            <Show when=move || measured.get()>
                {Tab::ALL
                    .map(|tab| {
                        view! {
                            <span class="rail-item" style:top=move || places.with(|p| p.tops.get(tab.index()).map(|top| format!("{top}px")))>
                                <Ico icon=tab.icon() />
                                <span class="rail-label">{tab.label()}</span>
                                <Show when=move || tab == Tab::Settings && update.with(Option::is_some)>
                                    <b class="rail-badge"></b>
                                </Show>
                            </span>
                        }
                    })
                    .collect_view()}
            </Show>
        </div>
    }
}

#[component]
pub fn Rail(
    section: Section,
    rail: RailState,
    /// Версия новой программы, если она есть.
    update: Memo<Option<String>>,
) -> impl IntoView {
    let nav = NodeRef::<Nav>::new();
    let open = rail.open;
    let places = use_places(nav, update, open);
    let arrows = move |e: KeyboardEvent| {
        let Some(root) = nav.get_untracked() else { return };
        let items = elements(&root, "button");
        let target = event_target::<Element>(&e);
        let Some(at) = items.iter().position(|item| item.is_same_node(Some(&target))) else { return };
        let Some(next) = rail_step(&e.key(), at, items.len()) else { return };
        e.prevent_default();
        let _ = items[next].focus();
    };
    let item = move |tab| view! { <Item tab=tab section=section open=open update=update /> };
    let toggle_icon = Signal::derive(move || if open.get() { Icon::PANEL_CLOSE } else { Icon::PANEL_OPEN });

    view! {
        <nav class="rail" node_ref=nav data-open=move || open.get().to_string() aria-label="Разделы" on:keydown=arrows
            data-tauri-drag-region="true">
            <div class="rail-mark" data-tauri-drag-region="true">
                <Mark />
                <span aria-hidden=move || (!open.get()).to_string()>"AIRoute"</span>
            </div>
            {Tab::ALL.into_iter().filter(|tab| *tab != Tab::Settings).map(item).collect_view()}
            <div class="rail-space" data-tauri-drag-region="true"></div>
            <Show when=move || open.get() && update.with(Option::is_some)>
                <button type="button" class="rail-update" on:click=move |e| section.go(Tab::Settings, e.detail() > 0)>
                    "Есть версия " {move || update.get()}
                </button>
            </Show>
            {item(Tab::Settings)}
            <Tooltip label="Развернуть меню" disabled=open>
                <button type="button" class="rail-item" aria-label=move || if open.get() { "Свернуть меню" } else { "Развернуть меню" }
                    aria-expanded=move || open.get().to_string() on:click=move |_| rail.toggle()>
                    <Ico icon=toggle_icon />
                    <span class="rail-label">"Свернуть"</span>
                </button>
            </Tooltip>
            <Highlight section=section places=places update=update />
        </nav>
    }
}
