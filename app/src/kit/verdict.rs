//! Слова о маршруте: что идёт через прокси, что нет и почему. Без DOM: проверяется тестами.

use airoute_contract::{AppId, Decision, LinkPhase, RouteOf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Danger,
    Idle,
    Frost,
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
    /// Переключатель этой программы.
    pub chosen: bool,
    pub phase: LinkPhase,
    pub frozen: bool,
    /// Защита включена: без связи выход закрыт. Без неё обещать это нельзя.
    pub protect: bool,
    /// Установлена на этом компьютере.
    pub here: bool,
    /// Переключатель меняли, пока она открыта.
    pub stale: bool,
}

/// Что меняет выключенная защита. Напрямую при обрыве ничего не идёт, пока работает AIRoute: нет только
/// заморозки, закрытой заслонки и отказа по стране.
pub const UNPROTECTED: &str = "при обрыве программы не замирают, а в закрытой стране ИИ-сервисы открыты";

/// Что сказать под названием программы. Обычное — включена, выключена — и так видно по переключателю.
pub fn exception(facts: Facts) -> Option<(Tone, &'static str)> {
    let Facts { chosen, phase, frozen, protect, here, stale } = facts;
    if !here {
        return Some((Tone::Idle, "Не установлен"));
    }
    if frozen {
        return Some((Tone::Frost, "Заморожен, ждёт связь"));
    }
    if stale {
        return Some((Tone::Warn, "Нужен перезапуск"));
    }
    match phase {
        LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked if chosen => Some((
            Tone::Warn,
            match (protect, phase) {
                (true, _) => "Выход закрыт",
                (false, LinkPhase::Blocked) => "Прокси в закрытой стране",
                (false, _) => "Нет связи с прокси",
            },
        )),
        _ => None,
    }
}

/// Что у программы идёт мимо прокси, даже когда она через него: заголовок и пояснение в раскрытой строке.
pub fn past_proxy(id: AppId, chosen: bool) -> Option<(&'static str, &'static str)> {
    match id {
        _ if !chosen => None,
        AppId::ChatGpt => Some(("Голосовой режим", "Обычно идёт по UDP, мимо HTTP-прокси")),
        AppId::Cursor => Some(("Плагины и HTTP MCP", "По сообщениям пользователей, загрузка плагинов через git и HTTP MCP идут мимо прокси")),
        AppId::Claude | AppId::Antigravity => None,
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
    pub protect: bool,
    /// Выключенный список, в котором этот адрес всё же есть.
    pub off_list: Option<&'a str>,
}

fn answer(tone: Tone, title: &'static str, text: impl Into<String>) -> Answer {
    Answer { tone, title, text: text.into(), addable: false }
}

/// Ответ на «Куда идёт адрес?». Программа отвечает по спискам, а включено ли всё и есть ли связь — добавляем здесь.
pub fn route_answer(route: &RouteOf, at: Where) -> Answer {
    let Where { on, phase, protect, off_list } = at;
    let direct = |text: String| answer(Tone::Idle, "Идёт напрямую", text);
    match route.route {
        Decision::Blocked if on => answer(Tone::Danger, "Не открывается", "Это слежка или реклама, AIRoute её не пропускает"),
        Decision::Blocked => direct("AIRoute выключен. Это слежка или реклама: после включения не откроется".into()),
        Decision::Direct => match off_list {
            Some(off) => direct(format!("Сайт видит ваш настоящий адрес. Список «{off}» выключен")),
            None => Answer { addable: true, ..direct("Сайт видит ваш настоящий адрес".into()) },
        },
        Decision::Proxy if !on => direct("AIRoute выключен. После включения пойдёт через прокси".into()),
        Decision::Proxy => match phase {
            LinkPhase::Online => answer(Tone::Good, "Идёт через прокси", "Сайт видит адрес прокси"),
            LinkPhase::Starting | LinkPhase::Checking | LinkPhase::Off => {
                answer(Tone::Idle, "Подключается", "Пойдёт через прокси, как только проверим связь")
            }
            LinkPhase::Blocked if !protect => answer(Tone::Danger, "Идёт через прокси", "Прокси в закрытой стране, а защита выключена"),
            _ => answer(Tone::Danger, "Сейчас закрыт", "Связи с прокси нет, а напрямую он не выйдет"),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_row_speaks_only_of_exceptions() {
        let calm = Facts { chosen: true, phase: LinkPhase::Online, frozen: false, protect: true, here: true, stale: false };
        let word = |facts| exception(facts).map(|(_, word)| word);
        assert_eq!(word(calm), None);
        assert_eq!(word(Facts { chosen: false, ..calm }), None);
        assert_eq!(word(Facts { here: false, ..calm }), Some("Не установлен"));
        assert_eq!(word(Facts { stale: true, ..calm }), Some("Нужен перезапуск"));
        let lost = Facts { phase: LinkPhase::Reconnecting, ..calm };
        assert_eq!(word(lost), Some("Выход закрыт"));
        assert_eq!(word(Facts { protect: false, ..lost }), Some("Нет связи с прокси"));
        assert_eq!(word(Facts { protect: false, phase: LinkPhase::Blocked, ..calm }), Some("Прокси в закрытой стране"));
        assert_eq!(word(Facts { chosen: false, ..lost }), None);
        assert_eq!(word(Facts { frozen: true, stale: true, ..lost }), Some("Заморожен, ждёт связь"));
    }

    #[test]
    fn a_routed_program_says_what_still_goes_past_the_proxy() {
        let title = |id, chosen| past_proxy(id, chosen).map(|(title, _)| title);
        assert_eq!(title(AppId::ChatGpt, true), Some("Голосовой режим"));
        assert_eq!(title(AppId::Cursor, true), Some("Плагины и HTTP MCP"));
        assert_eq!(title(AppId::ChatGpt, false), None);
        assert_eq!(title(AppId::Claude, true), None);
    }

    fn route(host: &str, route: Decision, group: Option<&str>) -> RouteOf {
        RouteOf { host: host.into(), route, group: group.map(Into::into) }
    }

    #[test]
    fn the_route_answer_counts_the_switch_and_the_link_not_only_the_lists() {
        let claude = route("claude.ai", Decision::Proxy, Some("claude"));
        let at = Where { on: true, phase: LinkPhase::Online, protect: true, off_list: None };
        assert_eq!(route_answer(&claude, at).title, "Идёт через прокси");
        assert_eq!(route_answer(&claude, Where { on: false, phase: LinkPhase::Off, ..at }).title, "Идёт напрямую");
        assert_eq!(route_answer(&claude, Where { phase: LinkPhase::Reconnecting, ..at }).title, "Сейчас закрыт");
        // без защиты строка программы и ответ про адрес говорят одно: связи нет, напрямую не идёт
        let open = Where { protect: false, phase: LinkPhase::Reconnecting, ..at };
        assert!(route_answer(&claude, open).text.contains("напрямую он не выйдет"));
        assert!(!UNPROTECTED.contains("ваш адрес"));
        assert_eq!(route_answer(&claude, Where { phase: LinkPhase::Blocked, ..open }).title, "Идёт через прокси");

        let unknown = route_answer(&route("x.ru", Decision::Direct, None), Where { ..at });
        assert!(unknown.text.contains("настоящий адрес"));
        assert!(unknown.addable);

        let off = route_answer(&route("perplexity.ai", Decision::Direct, None), Where { off_list: Some("Perplexity"), ..at });
        assert!(!off.addable);
        assert!(off.text.contains("Perplexity"));

        assert_eq!(route_answer(&route("a.claude.ai", Decision::Blocked, Some("claude")), at).title, "Не открывается");
    }
}
