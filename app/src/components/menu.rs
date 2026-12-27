//! Кнопка с меню. Меню — поповер браузера: лежит поверх всего, закрывается по Esc и нажатию мимо сам.

use leptos::children::ViewFn;
use leptos::ev;
use leptos::html::{Button, Div};
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

fn next_id() -> String {
    thread_local!(static LAST: Cell<u32> = const { Cell::new(0) });
    format!("menu-{}", LAST.with(|last| last.replace(last.get() + 1)))
}

/// Место меню: под кнопкой или над ней, где просторнее, и у того её края, который дальше от края окна.
fn place(button: &Element, menu: &HtmlElement) {
    const GAP: f64 = 6.0;
    let rect = button.get_bounding_client_rect();
    let size = |v: Result<wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    let (width, height) = (size(window().inner_width()), size(window().inner_height()));
    let below = height - rect.bottom();
    let set = |name: &str, value: Option<f64>| {
        let text = value.map_or_else(|| "auto".to_string(), |v| format!("{}px", v.round()));
        let _ = web_sys::HtmlElement::style(menu).set_property(name, &text);
    };
    let under = below >= 280.0 || below >= rect.top();
    set("top", under.then_some(rect.bottom() + GAP));
    set("bottom", (!under).then_some(height - rect.top() + GAP));
    let left = rect.left() + rect.width() / 2.0 < width / 2.0;
    let (from_left, from_right) = (rect.left().max(GAP), (width - rect.right()).max(GAP));
    set("left", left.then_some(from_left));
    set("right", (!left).then_some(from_right));
    // не шире и не выше места, что осталось до края окна: длинное название обрезается многоточием
    set("max-width", Some(width - if left { from_left } else { from_right } - GAP));
    set("max-height", Some((if under { below } else { rect.top() }) - GAP * 3.0));
}

fn items(menu: &Element) -> Vec<HtmlElement> {
    let Ok(found) = menu.query_selector_all("button:not(:disabled)") else { return vec![] };
    (0..found.length()).filter_map(|i| found.get(i)?.dyn_into().ok()).collect()
}

#[component]
pub fn Menu(
    /// Имя списка для чтения с экрана.
    #[prop(into)]
    label: Signal<String>,
    /// menu для действий, listbox для выбора одного.
    #[prop(default = "menu")]
    role: &'static str,
    /// Вид кнопки: `btn`, `ib`, `sel`.
    #[prop(into)]
    class: Signal<String>,
    /// Имя кнопки, если её содержимого мало (одни точки).
    #[prop(optional, into)]
    name: MaybeProp<String>,
    /// Что на кнопке.
    #[prop(into)]
    face: ViewFn,
    /// Строится заново при каждом открытии.
    children: ChildrenFn,
) -> impl IntoView {
    let id = next_id();
    let target = id.clone();
    let button = NodeRef::<Button>::new();
    let menu = NodeRef::<Div>::new();
    let open = RwSignal::new(false);
    // «toggle» приходит позже нажатия: к этому времени строку с меню могли убрать
    let shown = move || menu.try_get_untracked().flatten();
    let is_open = move || shown().is_some_and(|m| m.matches(":popover-open").unwrap_or(false));
    // до показа: место считается по кнопке, поэтому меню не прыгает
    let before = move |_: web_sys::Event| {
        let (Some(button), Some(menu)) = (button.try_get_untracked().flatten(), shown()) else { return };
        let opening = !is_open();
        if opening {
            place(&button, &menu);
        } else if document().active_element().is_some_and(|focused| menu.contains(Some(&focused))) {
            // пункт под фокусом сейчас исчезнет: сам браузер вернуть фокус уже не сможет
            let _ = button.focus();
        }
        open.try_set(opening);
    };
    let after = move |_: web_sys::Event| {
        let Some(menu) = shown().filter(|_| is_open()) else { return };
        let chosen = menu.query_selector("[aria-selected=true]").ok().flatten().and_then(|el| el.dyn_into::<HtmlElement>().ok());
        if let Some(first) = chosen.or_else(|| items(&menu).into_iter().next()) {
            let _ = first.focus();
        }
    };
    let close = move |_| {
        if let Some(menu) = shown() {
            let _ = menu.hide_popover();
        }
    };
    let keys = move |e: ev::KeyboardEvent| {
        let Some(menu) = shown() else { return };
        let list = items(&menu);
        let at = list.iter().position(|item| item.matches(":focus").unwrap_or(false));
        let next = match (e.key().as_str(), at) {
            (_, _) if list.is_empty() => return,
            ("ArrowDown", at) => at.map_or(0, |i| (i + 1) % list.len()),
            ("ArrowUp", at) => at.map_or(list.len() - 1, |i| (i + list.len() - 1) % list.len()),
            ("Home", _) => 0,
            ("End", _) => list.len() - 1,
            _ => return,
        };
        e.prevent_default();
        let _ = list[next].focus();
    };
    view! {
        <button type="button" node_ref=button class=class popovertarget=target aria-haspopup=role aria-expanded=move || open.get().to_string()
            aria-label=move || name.get()>
            <span class="btn-label">{face.run()}</span>
        </button>
        <div class="menu" id=id popover="auto" node_ref=menu role=role aria-label=label on:beforetoggle=before on:toggle=after on:click=close on:keydown=keys>
            <Show when=move || open.get()>{children()}</Show>
        </div>
    }
}
