//! Что написано на главной в каждом состоянии. Без времени и без DOM: обратный отсчёт и название страны передаются готовыми.

use crate::kit::format::list_text;
use airoute_contract::LinkPhase;

/// Имя состояния для стилей: атрибут data-state у окна.
pub fn state_name(phase: LinkPhase, has_proxy: bool) -> &'static str {
    match phase {
        _ if !has_proxy => "noproxy",
        LinkPhase::Off => "off",
        LinkPhase::Starting => "starting",
        LinkPhase::Online => "on",
        LinkPhase::Checking => "checking",
        LinkPhase::Reconnecting => "lost",
        LinkPhase::Offline => "offline",
        LinkPhase::Blocked => "blocked",
    }
}

/// Слово состояния. country — название страны выхода, пустое, если она неизвестна.
pub fn state_word(phase: LinkPhase, country: &str) -> String {
    let word = match phase {
        LinkPhase::Blocked if !country.is_empty() => return format!("Стоп: {country}"),
        LinkPhase::Off => "Выключено",
        LinkPhase::Starting => "Включаю",
        LinkPhase::Online => "Включено",
        LinkPhase::Checking => "Проверяю",
        LinkPhase::Reconnecting => "Нет связи",
        LinkPhase::Offline => "Нет сети",
        LinkPhase::Blocked => "Стоп",
    };
    word.into()
}

/// Что написано под кругом страны.
pub fn exit_label(phase: LinkPhase, country: &str) -> String {
    match phase {
        LinkPhase::Reconnecting => "Не отвечает".into(),
        LinkPhase::Offline => "Нет интернета".into(),
        _ if country.is_empty() => "Прокси".into(),
        _ => country.into(),
    }
}

pub struct Facts<'a> {
    pub phase: LinkPhase,
    /// Причина от программы, уже фразой.
    pub reason: &'a str,
    /// Название прокси, которым пользуемся.
    pub proxy: &'a str,
    /// Прокси, который выбрал человек, пока вместо него работает запасной.
    pub home: Option<&'a str>,
    pub released: bool,
    /// Открытые программы, выбранные идти через прокси.
    pub open: &'a [&'a str],
}

/// Причина без точки в конце: дальше идёт своя фраза или ничего.
fn bare(text: &str) -> &str {
    text.trim_end_matches(['.', ' '])
}

/// Одна фраза под маршрутом: что случилось и что с этим делать. Пустая, когда всё спокойно.
pub fn explain(f: &Facts) -> String {
    let closed = if f.released { ". Программы работают, но ИИ-сервисы закрыты" } else { "" };
    match f.phase {
        LinkPhase::Off if f.open.is_empty() => "ИИ-программы выходят в сеть с вашим настоящим адресом".into(),
        LinkPhase::Off => {
            let verb = if f.open.len() > 1 { "выходят" } else { "выходит" };
            format!("{} {verb} в сеть с вашим настоящим адресом", list_text(f.open))
        }
        LinkPhase::Online => match f.home {
            Some(home) => format!("Работает запасной: «{home}» не отвечает"),
            None => bare(f.reason).into(),
        },
        LinkPhase::Starting | LinkPhase::Checking => bare(f.reason).into(),
        LinkPhase::Reconnecting => {
            // «Прокси не отвечает» без подробностей ничего не добавляет к имени прокси
            let reason = bare(f.reason);
            let why = if reason.is_empty() || reason == "Прокси не отвечает" { format!("«{}» не отвечает", f.proxy) } else { reason.into() };
            why + closed
        }
        LinkPhase::Offline => format!("Проверьте Wi-Fi или кабель. Прокси подключится сам{closed}"),
        LinkPhase::Blocked if f.released => "Прокси вышел в закрытой стране. Программы работают, но ИИ-сервисы закрыты".into(),
        LinkPhase::Blocked => "Прокси вышел в закрытой стране. ИИ-сервисы закрыты".into(),
    }
}

/// Когда следующая попытка; None — она не назначена.
pub fn next_try(seconds: Option<i64>) -> Option<String> {
    seconds.map(|s| if s > 0 { format!("Попытка через {s} с") } else { "Пробую снова…".into() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts { phase: LinkPhase::Online, reason: "", proxy: "Мой", home: None, released: false, open: &["Claude", "ChatGPT"] }
    }

    #[test]
    fn a_calm_link_says_nothing_and_a_broken_one_names_the_proxy() {
        assert_eq!(explain(&facts()), "");
        assert_eq!(state_word(LinkPhase::Blocked, "Россия"), "Стоп: Россия");
        assert_eq!(state_word(LinkPhase::Blocked, ""), "Стоп");
        let lost = Facts { phase: LinkPhase::Reconnecting, reason: "Прокси не отвечает.", ..facts() };
        assert_eq!(explain(&lost), "«Мой» не отвечает");
        let why = Facts { reason: "Прокси не отвечает: тайм-аут", ..lost };
        assert_eq!(explain(&why), "Прокси не отвечает: тайм-аут");
        assert_eq!(next_try(Some(8)).as_deref(), Some("Попытка через 8 с"));
        assert_eq!(next_try(Some(0)).as_deref(), Some("Пробую снова…"));
        assert_eq!(next_try(None), None);
    }

    #[test]
    fn released_programs_are_told_the_services_stay_closed() {
        for phase in [LinkPhase::Reconnecting, LinkPhase::Offline, LinkPhase::Blocked] {
            let text = explain(&Facts { phase, released: true, ..facts() });
            assert!(text.contains("ИИ-сервисы закрыты"), "{text}");
        }
    }

    #[test]
    fn switched_off_names_who_goes_out_with_the_real_address() {
        let off = Facts { phase: LinkPhase::Off, ..facts() };
        assert_eq!(explain(&off), "Claude и ChatGPT выходят в сеть с вашим настоящим адресом");
        assert_eq!(explain(&Facts { open: &["Claude"], ..off }), "Claude выходит в сеть с вашим настоящим адресом");
        assert!(explain(&Facts { phase: LinkPhase::Off, open: &[], ..facts() }).starts_with("ИИ-программы"));
    }

    #[test]
    fn a_backup_names_the_proxy_it_stands_for() {
        let backup = Facts { proxy: "Рабочий", home: Some("Мой"), ..facts() };
        assert_eq!(explain(&backup), "Работает запасной: «Мой» не отвечает");
    }

    #[test]
    fn every_state_has_its_own_name_for_styles() {
        use LinkPhase::*;
        let names: std::collections::BTreeSet<_> =
            [Off, Starting, Online, Checking, Reconnecting, Offline, Blocked].map(|p| state_name(p, true)).into();
        assert_eq!(names.len(), 7);
        assert_eq!(state_name(Online, false), "noproxy");
        assert_eq!(exit_label(Online, "Нидерланды"), "Нидерланды");
        assert_eq!(exit_label(Offline, "Нидерланды"), "Нет интернета");
    }
}
