use super::ico::{Ico, Icon};
use crate::kit::format::country_name;
use airoute_contract::{CheckItem, Status};
use leptos::prelude::*;

fn line(item: CheckItem) -> impl IntoView {
    let (class, icon) = match item.status {
        Status::Ok => ("ck ok", Icon::CHECK),
        Status::Warn => ("ck warn", Icon::ALERT),
        Status::Fail => ("ck fail", Icon::X),
    };
    let text = if item.id == "country" && item.status == Status::Ok {
        country_name(&item.text.chars().take(2).collect::<String>())
    } else {
        item.text
    };
    view! {
        <li>
            <span class=class><Ico icon=icon /></span>
            <span class="nm">{item.name}</span>
            <span class="tx">{text}</span>
            <span class="ms">{item.ms.map(|ms| format!("{ms} мс"))}</span>
        </li>
    }
}

/// Итоги проверки прокси.
#[component]
pub fn CheckList(#[prop(into)] items: Signal<Vec<CheckItem>>) -> impl IntoView {
    view! { <ul class="checks">{move || items.get().into_iter().map(line).collect_view()}</ul> }
}
