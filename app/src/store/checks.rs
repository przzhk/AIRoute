use super::{Store, Toasts};
use crate::ipc::api;
use airoute_contract::{CheckItem, Status};
use leptos::prelude::*;

/// Ответ проверки прокси и когда он пришёл (мс с 1970).
#[derive(Clone, PartialEq)]
pub struct Checked {
    pub items: Vec<CheckItem>,
    pub at: i64,
}

impl Checked {
    pub fn problems(&self) -> usize {
        self.items.iter().filter(|item| item.status == Status::Fail).count()
    }
}

/// Проверка прокси. Считается только последний запуск: ответ прежнего, пришедший позже, не затирает новый.
#[derive(Clone, Copy)]
pub struct Checks {
    pub last: RwSignal<Option<Checked>>,
    pub checking: RwSignal<bool>,
    latest: StoredValue<u32>,
    toasts: Toasts,
}

impl Checks {
    /// Живут вместе с экраном, который их завёл. Вызывать в теле компонента.
    pub fn new() -> Checks {
        Checks { last: RwSignal::new(None), checking: RwSignal::new(false), latest: StoredValue::new(0), toasts: Store::get().toasts }
    }

    /// None — ответа нет, он уже не нужен или экран закрыли, не дождавшись.
    pub async fn run(self) -> Option<Checked> {
        let turn = self.latest.try_get_value()? + 1;
        self.latest.set_value(turn);
        self.checking.set(true);
        let answer = api::run_checks().await.map_err(|e| self.toasts.error(e)).ok();
        if self.latest.try_get_value() != Some(turn) {
            return None;
        }
        let checked = answer.map(|items| Checked { items, at: js_sys::Date::now() as i64 });
        if checked.is_some() {
            self.last.set(checked.clone());
        }
        self.checking.set(false);
        checked
    }

    pub fn clear(self) {
        self.last.set(None);
    }
}
