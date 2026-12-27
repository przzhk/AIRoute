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
    pub protect: bool,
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
        LinkPhase::Blocked if f.protect => "Прокси вышел в закрытой стране. ИИ-сервисы закрыты".into(),
        LinkPhase::Blocked => "Прокси вышел в закрытой стране".into(),
    }
}

/// Кого пора перезапустить; None — некого. Настройки у ChatGPT и codex в терминале общие, и кто из них открыт со старыми,
/// программа не различает: тогда `codex` — true и называются оба.
pub fn restart_line(names: &[&str], codex: bool) -> Option<String> {
    let names: Vec<&str> = names.iter().copied().chain(codex.then_some("codex в терминале")).collect();
    (!names.is_empty()).then(|| format!("Нужен перезапуск: {}", list_text(&names)))
}

/// Что сказать о попытках, пока нет связи. None в секундах — ищем без пауз, отсчитывать нечего.
pub fn next_try(phase: LinkPhase, seconds: Option<i64>) -> Option<String> {
    (phase == LinkPhase::Reconnecting).then(|| match seconds {
        Some(s) if s > 0 => format!("Попытка через {s} с"),
        Some(_) => "Пробую снова…".into(),
        None => "Ищу прокси…".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts { phase: LinkPhase::Online, reason: "", proxy: "Мой", home: None, released: false, protect: true, open: &["Claude", "ChatGPT"] }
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
        let next = |s| next_try(LinkPhase::Reconnecting, s);
        assert_eq!(next(Some(8)).as_deref(), Some("Попытка через 8 с"));
        assert_eq!(next(Some(0)).as_deref(), Some("Пробую снова…"));
        // поиск без пауз: отсчёта нет, но не молчим
        assert_eq!(next(None).as_deref(), Some("Ищу прокси…"));
        assert_eq!(next_try(LinkPhase::Offline, None), None);
    }

    #[test]
    fn programs_waiting_for_a_restart_are_named_in_one_line() {
        assert_eq!(restart_line(&[], false), None);
        assert_eq!(restart_line(&["Antigravity"], false).as_deref(), Some("Нужен перезапуск: Antigravity"));
        assert_eq!(restart_line(&["ChatGPT", "Antigravity"], true).as_deref(), Some("Нужен перезапуск: ChatGPT, Antigravity и codex в терминале"));
    }

    #[test]
    fn without_protection_a_closed_country_is_not_called_closed_services() {
        let open = Facts { phase: LinkPhase::Blocked, protect: false, ..facts() };
        assert_eq!(explain(&open), "Прокси вышел в закрытой стране");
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
