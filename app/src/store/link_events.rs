//! Журнал связи: последние события с запуска программы, новые сверху.

use super::quietly;
use crate::ipc::{api, on};
use airoute_contract::LinkEvent;
use leptos::prelude::*;

const LIMIT: usize = 50;

#[derive(Clone, Copy)]
pub struct LinkEvents {
    list: RwSignal<Vec<LinkEvent>>,
    started: StoredValue<bool>,
}

impl LinkEvents {
    pub(super) fn new() -> LinkEvents {
        LinkEvents { list: RwSignal::new(vec![]), started: StoredValue::new(false) }
    }

    /// Подписывается, когда журнал впервые показывают: в мини-окне его нет.
    pub fn list(self) -> Signal<Vec<LinkEvent>> {
        if !self.started.get_value() {
            self.started.set_value(true);
            let add = move |more| self.list.update(|list| *list = merged(more, std::mem::take(list)));
            on("link_event", move |event| add(vec![event]));
            quietly(api::events(), add);
        }
        self.list.into()
    }
}

/// Без повторов: событие могло прийти и само, и в ответе на запрос журнала.
fn merged(more: Vec<LinkEvent>, known: Vec<LinkEvent>) -> Vec<LinkEvent> {
    let mut all: Vec<LinkEvent> = vec![];
    for event in more.into_iter().chain(known) {
        if !all.contains(&event) {
            all.push(event);
        }
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.ts));
    all.truncate(LIMIT);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_contract::EventKind;

    fn event(ts: i64, text: &str) -> LinkEvent {
        LinkEvent { ts, kind: EventKind::Back, text: text.into() }
    }

    #[test]
    fn journal_is_newest_first_without_repeats_and_bounded() {
        let known = vec![event(3, "в"), event(1, "а")];
        assert_eq!(merged(vec![event(2, "б"), event(3, "в")], known), [event(3, "в"), event(2, "б"), event(1, "а")]);
        assert_eq!(merged((0..60).map(|i| event(i, "")).collect(), vec![]).len(), LIMIT);
    }
}
