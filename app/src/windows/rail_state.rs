//! Раскрыто ли меню; выбор запоминается. Ширина меняется сразу, а страница (stage) чуть подъезжает,
//! пока само меню открывается обрезкой: раскладка считается один раз.

use crate::kit::dom::{reduced_motion, remember, remembered};
use crate::kit::motion::{animate, Timing, CLOSE, OPEN};
use leptos::html::Div;
use leptos::prelude::*;

const KEY: &str = "rail";

#[derive(Clone, Copy)]
pub struct RailState {
    pub open: RwSignal<bool>,
    pub stage: NodeRef<Div>,
}

impl RailState {
    pub fn toggle(self) {
        let next = !self.open.get_untracked();
        remember(KEY, if next { "open" } else { "closed" });
        self.open.set(next);
    }
}

fn saved() -> bool {
    #[cfg(feature = "demo")]
    if let Some(forced) = crate::demo::param(KEY) {
        return forced == "open";
    }
    remembered(KEY).as_deref() == Some("open")
}

pub fn use_rail() -> RailState {
    let open = RwSignal::new(saved());
    let stage = NodeRef::<Div>::new();
    Effect::new(move |was: Option<bool>| {
        let now = open.get();
        if let Some(el) = stage.get_untracked().filter(|_| was.is_some_and(|was| was != now)) {
            let from = if reduced_motion() {
                "none".to_string()
            } else {
                format!("translateX({}px)", if now { -16 } else { 16 })
            };
            animate(
                &el,
                [vec![("opacity", 0.5.into()), ("transform", from.into())], vec![("opacity", 1.into()), ("transform", "none".into())]],
                &Timing::out(if now { OPEN } else { CLOSE }),
            );
        }
        now
    });
    RailState { open, stage }
}
