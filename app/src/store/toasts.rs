//! Сообщения внизу окна. Рисует их компонент Toasts, показать может кто угодно.

use leptos::prelude::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Ok,
    Err,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToastItem {
    pub id: u32,
    pub text: String,
    pub kind: ToastKind,
}

/// Больше трёх сразу не показывается: старые уступают место.
const VISIBLE: usize = 3;

#[derive(Clone, Copy)]
pub struct Toasts {
    list: RwSignal<Vec<ToastItem>>,
    last: StoredValue<u32>,
}

impl Toasts {
    pub(super) fn new() -> Toasts {
        Toasts { list: RwSignal::new(vec![]), last: StoredValue::new(0) }
    }

    pub fn list(self) -> Vec<ToastItem> {
        self.list.get()
    }

    pub fn ok(self, text: impl Into<String>) {
        self.push(text.into(), ToastKind::Ok);
    }

    pub fn error(self, text: impl Into<String>) {
        self.push(text.into(), ToastKind::Err);
    }

    /// Ответ программы: если хоть одно сообщение о неудаче, все показываются как ошибки.
    pub(super) fn show_all(self, msgs: &[String]) {
        let kind = if msgs.iter().any(|m| sounds_bad(m)) { ToastKind::Err } else { ToastKind::Ok };
        for text in msgs.iter().filter(|m| !m.is_empty()) {
            self.push(text.clone(), kind);
        }
    }

    pub fn dismiss(self, id: u32) {
        self.list.update(|list| list.retain(|t| t.id != id));
    }

    fn push(self, text: String, kind: ToastKind) {
        let id = self.last.get_value() + 1;
        self.last.set_value(id);
        self.list.update(|list| {
            if list.len() == VISIBLE {
                list.remove(0);
            }
            list.push(ToastItem { id, text, kind });
        });
        let shown = Duration::from_millis(if kind == ToastKind::Err { 8000 } else { 4500 });
        set_timeout(move || self.dismiss(id), shown);
    }
}

fn sounds_bad(msg: &str) -> bool {
    let msg = msg.to_lowercase();
    ["не удалось", "ошибк", "не найден", "сначала"].iter().any(|sign| msg.contains(sign))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_recognised_by_words_in_any_case() {
        assert!(sounds_bad("Не удалось прописать PAC"));
        assert!(sounds_bad("Сначала добавьте прокси."));
        assert!(!sounds_bad("Прокси удалён."));
    }
}
