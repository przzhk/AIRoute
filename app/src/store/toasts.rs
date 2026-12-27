//! Сообщения внизу окна. Рисует их компонент Toasts, показать может кто угодно.

use super::AppState;
use airoute_contract::{Applied, State};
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

    /// Ответ на действие: состояние в окно, сообщения и неудачи — человеку. Мимо этого ответ не разбирают.
    pub fn reply(self, app: AppState, applied: &Applied) {
        app.publish(applied.state.clone());
        for (text, kind) in replies(&applied.msgs, &applied.errors, &above(&applied.state)) {
            self.push(text, kind);
        }
    }

    pub fn dismiss(self, id: u32) {
        self.list.update(|list| list.retain(|t| t.id != id));
    }

    fn push(self, text: String, kind: ToastKind) {
        let id = self.last.get_value() + 1;
        self.last.set_value(id);
        self.list.update(|list| add(list, ToastItem { id, text, kind }));
        let shown = Duration::from_millis(if kind == ToastKind::Err { 8000 } else { 4500 });
        set_timeout(move || self.dismiss(id), shown);
    }
}

/// Неудачи, которые человек и так видит полосой под меню. В мини-окне полосы нет, а открытый лист её закрывает.
fn above(state: &State) -> Vec<String> {
    let covered = || document().query_selector("[data-window=mini], dialog[open]").ok().flatten().is_some();
    if state.apply_errors.is_empty() || covered() { vec![] } else { state.apply_errors.clone() }
}

/// Неудачи — одним сообщением: по отдельности первые из них вытеснялись бы следующими. О тех, что уже на экране
/// (`shown`), второй раз не говорится.
fn replies(msgs: &[String], errors: &[String], shown: &[String]) -> Vec<(String, ToastKind)> {
    let said = msgs.iter().map(|m| (m.clone(), ToastKind::Ok));
    let errors: Vec<&str> = errors.iter().filter(|e| !shown.contains(e)).map(String::as_str).collect();
    let failed = (!errors.is_empty()).then(|| (errors.join("\n"), ToastKind::Err));
    said.chain(failed).collect()
}

/// Повтор заменяет прежнее; когда места нет, первыми уходят удачи: о неудаче человек должен узнать.
fn add(list: &mut Vec<ToastItem>, next: ToastItem) {
    list.retain(|t| t.text != next.text);
    if list.len() == VISIBLE {
        let oldest_ok = list.iter().position(|t| t.kind == ToastKind::Ok);
        list.remove(oldest_ok.unwrap_or(0));
    }
    list.push(next);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(msgs: &[&str], errors: &[&str]) -> Vec<(String, ToastKind)> {
        let text = |all: &[&str]| all.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        replies(&text(msgs), &text(errors), &[])
    }

    /// Ни одна из этих фраз не узнавалась по словам и показывалась с галочкой.
    #[test]
    fn what_windows_refused_is_an_error_whatever_its_words() {
        let failures = [
            "Автонастройка Windows: Windows не приняла настройки прокси",
            "Автонастройка Windows: Windows приняла настройки прокси, но не обновила их у программ",
            "Автонастройка Windows: Windows не применила настройки прокси",
            "Локальный релей AIRoute не запущен, поэтому настройки системы не меняю.",
            "Codex CLI: Отказано в доступе. (os error 5)",
        ];
        for failure in failures {
            assert_eq!(answer(&[], &[failure]), [(failure.to_string(), ToastKind::Err)]);
        }
        let shown = answer(&["Прокси удалён."], &failures);
        assert_eq!(shown, [("Прокси удалён.".to_string(), ToastKind::Ok), (failures.join("\n"), ToastKind::Err)]);
    }

    #[test]
    fn a_failure_already_on_the_screen_is_not_said_again() {
        let [codex, windows] = ["Codex CLI: отказано", "Windows: не вышло"].map(String::from);
        let errors = [codex.clone(), windows.clone()];
        assert_eq!(replies(&[], &errors, &errors), []);
        assert_eq!(replies(&[], &errors, &[codex]), [(windows, ToastKind::Err)]);
    }

    #[test]
    fn successes_give_way_first_and_repeats_do_not_stack() {
        let mut list = vec![];
        let item = |id, text: &str, kind| ToastItem { id, text: text.into(), kind };
        add(&mut list, item(1, "отказ", ToastKind::Err));
        for (id, text) in [(2, "а"), (3, "б"), (4, "в"), (5, "в")] {
            add(&mut list, item(id, text, ToastKind::Ok));
        }
        assert_eq!(list.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 3, 5]);
    }
}
