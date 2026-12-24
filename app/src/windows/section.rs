//! Текущий раздел. Мышью: страница проявляется, приезжая на несколько пикселей с той стороны меню,
//! где стоит раздел. С клавиатуры (Ctrl+1 … Ctrl+4, Enter) — сразу, без движения.

use super::Tab;
use crate::kit::dom::reduced_motion;
use crate::kit::motion::{animate, Timing, PAGE};
use crate::kit::rail_keys::{section_shortcut, Press};
use leptos::ev;
use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::JsValue;
use web_sys::Animation;

/// Где стоим и как пришли.
#[derive(Clone, Copy)]
struct Current {
    tab: Tab,
    from: Tab,
    animate: bool,
}

#[derive(Clone, Copy)]
pub struct Section {
    current: RwSignal<Current>,
    pub tab: Memo<Tab>,
    /// Последний переход сделан без движения: отметка меню тоже не едет.
    pub instant: Memo<bool>,
}

impl Section {
    /// animate — нажали мышью.
    pub fn go(self, next: Tab, animate: bool) {
        let from = self.current.get_untracked().tab;
        if from != next {
            self.current.set(Current { tab: next, from, animate });
        }
    }
}

/// Раздел из адреса страницы: с ним открывается окно, которое убирали из памяти.
fn first_tab() -> Tab {
    let hash = || window().location().hash().ok().map(|hash| hash.trim_start_matches('#').to_string());
    #[cfg(feature = "demo")]
    let id = crate::demo::param("view").or_else(hash);
    #[cfg(not(feature = "demo"))]
    let id = hash();
    id.and_then(|id| Tab::by_id(&id)).unwrap_or(Tab::Home)
}

pub fn use_section(stage: NodeRef<Div>, enabled: Memo<bool>) -> Section {
    let first = first_tab();
    let current = RwSignal::new(Current { tab: first, from: first, animate: false });
    let tab = Memo::new(move |_| current.get().tab);
    let instant = Memo::new(move |_| !current.get().animate);
    let section = Section { current, tab, instant };

    let shortcuts = window_event_listener(ev::keydown, move |e| {
        if !enabled.get_untracked() {
            return;
        }
        let code = e.code();
        let press = Press { code: &code, ctrl: e.ctrl_key(), alt: e.alt_key(), shift: e.shift_key(), meta: e.meta_key() };
        let Some(n) = section_shortcut(press, Tab::ALL.len()) else { return };
        if document().query_selector("dialog[open]").ok().flatten().is_some() {
            return;
        }
        e.prevent_default();
        section.go(Tab::ALL[n], false);
    });
    on_cleanup(move || shortcuts.remove());

    let running = StoredValue::new_local(None::<Animation>);
    Effect::new(move |_| {
        let tab = tab.get();
        if let Ok(history) = window().history() {
            let state = history.state().unwrap_or(JsValue::NULL);
            let _ = history.replace_state_with_url(&state, "", Some(&format!("#{}", tab.id())));
        }
        if let Some(animation) = running.try_update_value(Option::take).flatten() {
            animation.cancel();
        }
        let Current { from, animate: moved, .. } = current.get_untracked();
        let Some(el) = stage.get_untracked().filter(|_| moved) else { return };
        let shift = if reduced_motion() {
            "none".to_string()
        } else {
            format!("translateY({}px)", if tab.index() > from.index() { 10 } else { -10 })
        };
        running.set_value(Some(animate(
            &el,
            [vec![("opacity", 0.into()), ("transform", shift.into())], vec![("opacity", 1.into()), ("transform", "none".into())]],
            &Timing::out(PAGE),
        )));
    });

    section
}
