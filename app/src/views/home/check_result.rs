//! Проверка прокси: её ответ и итог под шапкой связи — что вышло и как давно.

use crate::components::ico::{Ico, Icon};
use crate::store::Store;
use airoute_contract::{CheckItem, Status};
use leptos::prelude::*;

/// Ответ последней проверки и когда он пришёл (мс с 1970).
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

#[component]
pub fn CheckResult(#[prop(into)] problems: Signal<usize>, #[prop(into)] at: Signal<i64>, on_open: Callback<()>) -> impl IntoView {
    let minutes = Store::get().clock.read(move || ((js_sys::Date::now() - at.get() as f64) / 60_000.0).round() as i64);
    let bad = move || problems.get() > 0;
    view! {
        <button class=move || if bad() { "check-res bad" } else { "check-res good" } on:click=move |_| on_open.run(())>
            <Ico icon=Signal::derive(move || if bad() { Icon::ALERT } else { Icon::CHECK }) />
            {move || if bad() { format!("Есть проблемы: {}", problems.get()) } else { "Всё работает".into() }}
            {move || match minutes.get() {
                0 => ", только что".to_string(),
                ago => format!(", {ago} мин назад"),
            }}
            <span class="more">"Подробнее"</span>
        </button>
    }
}
