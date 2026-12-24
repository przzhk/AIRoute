//! Слова о маршруте: что идёт через прокси, что нет и почему. Без DOM: проверяется тестами.

use crate::kit::format::list_text;
use airoute_contract::{Decision, LinkPhase, RouteOf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Danger,
    Idle,
    Frost,
}

impl Tone {
    /// Имя для стилей: `st-good`, `st-warn` и так далее.
    pub fn name(self) -> &'static str {
        match self {
            Tone::Good => "good",
            Tone::Warn => "warn",
            Tone::Danger => "danger",
            Tone::Idle => "idle",
            Tone::Frost => "frost",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub tone: Tone,
    pub word: &'static str,
    pub why: Option<String>,
}

impl Verdict {
    pub fn new(tone: Tone, word: &'static str, why: impl Into<String>) -> Verdict {
        Verdict { tone, word, why: Some(why.into()) }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// Главный переключатель AIRoute.
    pub on: bool,
    /// Переключатель этой программы или набора.
    pub chosen: bool,
    pub phase: LinkPhase,
    pub frozen: bool,
    /// Защита включена: без связи выход закрыт. Без неё обещать это нельзя.
    pub protect: bool,
    /// Программа сейчас открыта: тогда «напрямую» заметнее.
    pub running: bool,
}

/// Куда сейчас идёт программа или набор адресов.
pub fn verdict(facts: Facts) -> Verdict {
    let Facts { on, chosen, phase, frozen, protect, running } = facts;
    if frozen {
        return Verdict::new(Tone::Frost, "заморожен", "ждёт связь с прокси");
    }
    if !chosen {
        let tone = if on && running { Tone::Warn } else { Tone::Idle };
        return Verdict::new(tone, "напрямую", "переключатель выключен");
    }
    if !on {
        return Verdict::new(Tone::Idle, "напрямую", "AIRoute выключен");
    }
    let shut = if protect { "выход закрыт" } else { "нет связи" };
    match phase {
        LinkPhase::Online => Verdict { tone: Tone::Good, word: "через прокси", why: None },
        LinkPhase::Off | LinkPhase::Starting | LinkPhase::Checking => Verdict::new(Tone::Idle, "подключается", "проверяем прокси"),
        LinkPhase::Reconnecting => Verdict::new(Tone::Warn, shut, "прокси не отвечает"),
        LinkPhase::Offline => Verdict::new(Tone::Warn, shut, "нет сети"),
        LinkPhase::Blocked => Verdict::new(Tone::Danger, shut, "страна прокси не подходит"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub tone: Tone,
    pub title: &'static str,
    pub text: String,
    /// Предложить добавить в свои адреса.
    pub addable: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Where<'a> {
    pub on: bool,
    pub phase: LinkPhase,
    /// Название списка, по которому программа решила маршрут; None — это свой адрес или списка нет.
    pub list: Option<&'a str>,
    /// Выключенный список, в котором этот адрес всё же есть.
    pub off_list: Option<&'a str>,
}

fn answer(tone: Tone, title: &'static str, text: impl Into<String>) -> Answer {
    Answer { tone, title, text: text.into(), addable: false }
}

/// Ответ на «Куда идёт адрес?». Программа отвечает по спискам, а включено ли всё и есть ли связь — добавляем здесь.
pub fn route_answer(route: &RouteOf, at: Where) -> Answer {
    let Where { on, phase, list, off_list } = at;
    let from = list.map_or_else(|| "Это один из ваших адресов.".to_string(), |list| format!("Есть в списке «{list}»."));
    match route.route {
        Decision::Blocked if on => answer(
            Tone::Danger,
            "Не открывается",
            format!("Адрес слежки или рекламы из списка «{}»: программа его не пропускает.", list.unwrap_or("AIRoute")),
        ),
        Decision::Blocked => {
            answer(Tone::Idle, "Напрямую", "AIRoute выключен. Когда включите, этот адрес слежки или рекламы не будет открываться.")
        }
        Decision::Direct => match off_list {
            Some(off) => answer(Tone::Idle, "Напрямую", format!("Есть в списке «{off}», но его переключатель выключен.")),
            None => Answer { addable: true, ..answer(Tone::Idle, "Напрямую", "Этого адреса нет в списках.") },
        },
        Decision::Proxy if !on => answer(Tone::Idle, "Напрямую", format!("{from} AIRoute выключен, после включения пойдёт через прокси.")),
        Decision::Proxy => match phase {
            LinkPhase::Online => answer(Tone::Good, "Через прокси", from),
            LinkPhase::Starting | LinkPhase::Checking | LinkPhase::Off => {
                answer(Tone::Idle, "Подключаемся", format!("{from} Пойдёт через прокси, как только связь будет проверена."))
            }
            _ => answer(Tone::Danger, "Сейчас закрыт", format!("{from} Связи с прокси нет, а напрямую он не выпускается.")),
        },
    }
}

/// «Claude, ChatGPT и ещё 3»: больше `limit` названий в одной строке не читаются (обычно три).
pub fn short_list<S: AsRef<str>>(names: &[S], limit: usize) -> String {
    if names.len() <= limit {
        return list_text(names);
    }
    let shown = limit.saturating_sub(1);
    let head = names[..shown].iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ");
    format!("{head} и ещё {}", names.len() - shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Facts {
        Facts { on: true, chosen: true, phase: LinkPhase::Online, frozen: false, protect: true, running: false }
    }

    #[test]
    fn a_program_row_says_where_it_goes_and_why() {
        assert_eq!(verdict(base()), Verdict { tone: Tone::Good, word: "через прокси", why: None });
        assert_eq!(verdict(Facts { chosen: false, ..base() }).why.as_deref(), Some("переключатель выключен"));
        assert_eq!(verdict(Facts { chosen: false, running: true, ..base() }).tone, Tone::Warn);
        assert_eq!(verdict(Facts { on: false, phase: LinkPhase::Off, ..base() }).why.as_deref(), Some("AIRoute выключен"));
        assert_eq!(verdict(Facts { phase: LinkPhase::Reconnecting, ..base() }).word, "выход закрыт");
        assert_eq!(verdict(Facts { phase: LinkPhase::Reconnecting, protect: false, ..base() }).word, "нет связи");
        assert_eq!(verdict(Facts { phase: LinkPhase::Blocked, ..base() }).tone, Tone::Danger);
        assert_eq!(verdict(Facts { phase: LinkPhase::Blocked, frozen: true, ..base() }).word, "заморожен");
    }

    fn route(host: &str, route: Decision, group: Option<&str>) -> RouteOf {
        RouteOf { host: host.into(), route, group: group.map(Into::into) }
    }

    #[test]
    fn the_route_answer_counts_the_switch_and_the_link_not_only_the_lists() {
        let claude = route("claude.ai", Decision::Proxy, Some("claude"));
        let at = Where { on: true, phase: LinkPhase::Online, list: Some("Claude"), off_list: None };
        assert_eq!(route_answer(&claude, at).title, "Через прокси");
        assert_eq!(route_answer(&claude, Where { on: false, phase: LinkPhase::Off, ..at }).title, "Напрямую");
        assert_eq!(route_answer(&claude, Where { phase: LinkPhase::Reconnecting, ..at }).title, "Сейчас закрыт");

        let unknown = route_answer(&route("x.ru", Decision::Direct, None), Where { list: None, ..at });
        assert!(unknown.text.contains("нет в списках"));
        assert!(unknown.addable);

        let off = route_answer(&route("perplexity.ai", Decision::Direct, None), Where { list: None, off_list: Some("Perplexity"), ..at });
        assert!(!off.addable);
        assert!(off.text.contains("Perplexity"));

        assert_eq!(route_answer(&route("a.claude.ai", Decision::Blocked, Some("claude")), at).title, "Не открывается");
    }

    #[test]
    fn a_long_list_of_names_is_cut_with_words() {
        assert_eq!(short_list::<&str>(&[], 3), "");
        assert_eq!(short_list(&["Claude", "ChatGPT"], 3), "Claude и ChatGPT");
        assert_eq!(short_list(&["Claude", "ChatGPT", "Grok"], 3), "Claude, ChatGPT и Grok");
        assert_eq!(short_list(&["a", "b", "c", "d", "e"], 3), "a, b и ещё 3");
    }
}
