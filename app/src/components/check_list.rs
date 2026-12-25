//! Проверка прокси одной строкой: галочка, если всё хорошо, и слова, если нет.

use super::ico::{Ico, Icon};
use airoute_contract::{CheckItem, Status};
use leptos::prelude::*;

/// Короткое имя: длинные у программы только про связь и страну.
fn name(item: &CheckItem) -> &str {
    match item.id.as_str() {
        "conn" => "Прокси",
        "country" => "Страна",
        _ => &item.name,
    }
}

/// Что сказать о строке: хорошее — именем и временем, остальное — причиной.
fn text(item: &CheckItem) -> String {
    let name = name(item);
    let ms = item.ms.map(|ms| format!("{ms} мс"));
    match item.status {
        Status::Ok => ms.map_or_else(|| name.into(), |ms| format!("{name} {ms}")),
        _ => [Some(format!("{name}: {}", lower(&item.text))), ms].into_iter().flatten().collect::<Vec<_>>().join(", "),
    }
}

/// Со строчной буквы, если это не имя и не сокращение.
fn lower(text: &str) -> String {
    let mut chars = text.trim_end_matches('.').chars();
    let Some(first) = chars.next() else { return String::new() };
    let rest = chars.as_str();
    if rest.chars().next().is_some_and(char::is_uppercase) || first.is_ascii() { format!("{first}{rest}") } else { first.to_lowercase().chain(rest.chars()).collect() }
}

fn line(item: CheckItem) -> impl IntoView {
    let (class, icon, mark) = match item.status {
        Status::Ok => ("", Icon::CHECK, "small good"),
        Status::Warn => ("warn", Icon::ALERT, "small"),
        Status::Fail => ("bad", Icon::X, "small"),
        Status::Unknown => ("muted", Icon::MINUS, "small"),
    };
    view! { <li class=class><Ico icon=icon class=mark />{text(&item)}</li> }
}

/// Строки ответа программы (core/src/check.rs): ждём под теми же именами, чтобы блок не менял их и высоту.
const WAITING: [&str; 6] = ["Прокси", "Страна", "api.anthropic.com", "claude.ai", "api.openai.com", "Google (Antigravity)"];

/// Итог проверки; пока она идёт — те же строки с кружками ожидания.
#[component]
pub fn CheckList(#[prop(into)] items: Signal<Vec<CheckItem>>, #[prop(into)] waiting: Signal<bool>) -> impl IntoView {
    let shown = move || {
        if waiting.get() {
            return WAITING.map(|name| view! { <li class="muted"><Ico icon=Icon::WAIT class="small spin" />{name}</li> }).collect_view().into_any();
        }
        items.get().into_iter().map(line).collect_view().into_any()
    };
    view! { <ul class="checks" role="status" aria-label="Проверка прокси">{shown}</ul> }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, name: &str, status: Status, text: &str, ms: Option<u64>) -> CheckItem {
        CheckItem { id: id.into(), name: name.into(), status, text: text.into(), ms }
    }

    #[cfg(feature = "demo")]
    #[test]
    fn the_waiting_rows_are_named_like_the_answer() {
        let answer = crate::demo::data::checks(None);
        assert_eq!(WAITING.to_vec(), answer.iter().map(name).collect::<Vec<_>>());
    }

    #[test]
    fn a_good_line_is_short_and_a_bad_one_says_why() {
        assert_eq!(text(&item("conn", "Связь с прокси", Status::Ok, "Внешний IP: 1.2.3.4", Some(84))), "Прокси 84 мс");
        assert_eq!(text(&item("country", "Страна IP", Status::Ok, "NL", None)), "Страна");
        assert_eq!(text(&item("claude", "Claude", Status::Warn, "Отвечает медленно", Some(940))), "Claude: отвечает медленно, 940 мс");
        assert_eq!(text(&item("claude", "claude.ai", Status::Unknown, "без браузера не проверить", Some(240))), "claude.ai: без браузера не проверить, 240 мс");
        assert_eq!(text(&item("conn", "Связь с прокси", Status::Fail, "Прокси не ответил вовремя.", None)), "Прокси: прокси не ответил вовремя");
        assert_eq!(text(&item("country", "Страна IP", Status::Fail, "RU — Claude там не работает", None)), "Страна: RU — Claude там не работает");
    }
}
