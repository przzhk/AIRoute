//! Что написано на поле в каждой фазе. Без времени и без DOM: обратный отсчёт и название страны передаются готовыми.

use crate::kit::format::list_text;
use airoute_contract::LinkPhase;

// первые части, которые в названии не склоняются: «Коста-Рику», «Сьерра-Леоне»
const FIXED: [&str; 4] = ["Папуа", "Коста", "Сьерра", "Буркина"];

fn accusative_part(part: &str) -> String {
    if FIXED.contains(&part) || part.ends_with("уа") || part == part.to_uppercase() {
        return part.into();
    }
    [("ая", "ую"), ("ия", "ию"), ("а", "у"), ("я", "ю")]
        .iter()
        .find_map(|(from, to)| part.strip_suffix(from).map(|stem| format!("{stem}{to}")))
        .unwrap_or_else(|| part.into())
}

/// «через Нидерланды», «через Германию», «через Южную Корею»: название страны в винительном падеже.
pub fn accusative(name: &str) -> String {
    let word = |w: &str| w.split('-').map(accusative_part).collect::<Vec<_>>().join("-");
    name.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

// страны, где сервисы ИИ закрыты: для них фраза склоняется, остальные называются отдельно
fn where_closed(code: &str) -> Option<&'static str> {
    Some(match code {
        "RU" => "в России",
        "BY" => "в Беларуси",
        "CN" => "в Китае",
        "IR" => "в Иране",
        "KP" => "в Северной Корее",
        "CU" => "на Кубе",
        "SY" => "в Сирии",
        "HK" => "в Гонконге",
        "MO" => "в Макао",
        "VE" => "в Венесуэле",
        "AF" => "в Афганистане",
        _ => return None,
    })
}

fn exited_in(f: &Facts) -> String {
    match where_closed(&f.country.to_uppercase()) {
        Some(place) => format!("Прокси вышел {place}."),
        None if !f.country.is_empty() => format!("Прокси вышел в стране, где сервисы ИИ закрыты: {}.", f.country_name),
        None => "Прокси вышел в стране, где сервисы ИИ закрыты.".into(),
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

/// Что написано под прокси на линии.
pub fn proxy_label(phase: LinkPhase, country: &str) -> String {
    match phase {
        LinkPhase::Reconnecting => "Не отвечает".into(),
        LinkPhase::Offline => "Нет сети".into(),
        _ if country.is_empty() => "Прокси".into(),
        _ => country.into(),
    }
}

pub struct Facts<'a> {
    pub phase: LinkPhase,
    /// Код страны выхода и её название.
    pub country: &'a str,
    pub country_name: &'a str,
    /// Причина от программы, уже фразой.
    pub reason: &'a str,
    pub on_backup: bool,
    /// Название прокси, которым пользуемся.
    pub proxy: &'a str,
    pub protect: bool,
    pub released: bool,
    pub frozen: Vec<&'a str>,
    /// Секунды до следующей попытки; None, если она не назначена.
    pub retry_in: Option<i64>,
}

fn frozen_text(names: &[&str]) -> String {
    format!("{} {}", list_text(names), if names.len() > 1 { "заморожены" } else { "заморожен" })
}

fn closed(f: &Facts) -> String {
    if !f.protect {
        "Защита от утечки выключена: программы могут выйти в сеть напрямую.".into()
    } else if f.released {
        "Программы разморожены, но сервисы ИИ остаются закрытыми.".into()
    } else if !f.frozen.is_empty() {
        format!("{}.", frozen_text(&f.frozen))
    } else {
        "Сервисы ИИ закрыты.".into()
    }
}

/// Причина от программы приходит без точки: дописываем, чтобы фразы не слипались.
fn sentence(text: &str) -> String {
    if text.ends_with(['.', '!', '?', '…']) {
        text.into()
    } else {
        format!("{text}.")
    }
}

/// Фраза под словом состояния.
pub fn explain(f: &Facts) -> String {
    match f.phase {
        LinkPhase::Off => "Программы ИИ выходят в сеть напрямую, через ваш обычный адрес.".into(),
        LinkPhase::Starting | LinkPhase::Checking if !f.reason.is_empty() => sentence(f.reason),
        LinkPhase::Starting => "Запускаю соединение и узнаю страну выхода. Это несколько секунд.".into(),
        LinkPhase::Checking => "Что-то изменилось в сети. Проверяю прокси, прежде чем пускать программы дальше.".into(),
        LinkPhase::Online if f.on_backup => format!("Основной прокси не отвечает, работает запасной «{}». Вернусь, когда основной оживёт.", f.proxy),
        LinkPhase::Online if !f.reason.is_empty() => sentence(f.reason),
        LinkPhase::Online if !f.country.is_empty() => format!("Программы ИИ выходят в сеть через {}.", accusative(f.country_name)),
        LinkPhase::Online => "Программы ИИ выходят в сеть через прокси.".into(),
        LinkPhase::Offline => format!("Нет подключения к сети. {}", closed(f)),
        LinkPhase::Blocked => format!("{} {}", exited_in(f), closed(f)),
        LinkPhase::Reconnecting => {
            let next = match f.retry_in {
                None => "Пробуем снова.".into(),
                Some(seconds) if seconds > 0 => format!("Пробуем снова через {seconds} с."),
                Some(_) => "Пробуем снова…".into(),
            };
            let reason = if f.reason.is_empty() { "Прокси не отвечает" } else { f.reason };
            format!("{} {} {next}", sentence(reason), closed(f))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts<'static> {
        Facts {
            phase: LinkPhase::Online,
            country: "NL",
            country_name: "Нидерланды",
            reason: "",
            on_backup: false,
            proxy: "Мой",
            protect: true,
            released: false,
            frozen: vec![],
            retry_in: None,
        }
    }

    #[test]
    fn phase_words_decline_the_country_and_name_the_frozen_and_the_next_try() {
        assert_eq!(explain(&facts()), "Программы ИИ выходят в сеть через Нидерланды.");
        let names = ["Германия", "Южная Корея", "Гвинея-Бисау", "США", "Коста-Рика", "Папуа — Новая Гвинея"];
        assert_eq!(names.map(accusative), ["Германию", "Южную Корею", "Гвинею-Бисау", "США", "Коста-Рику", "Папуа — Новую Гвинею"]);
        assert_eq!(state_word(LinkPhase::Blocked, "Россия"), "Стоп: Россия");
        assert_eq!(state_word(LinkPhase::Blocked, ""), "Стоп");
        let blocked = Facts { phase: LinkPhase::Blocked, country: "RU", country_name: "Россия", frozen: vec!["Claude"], ..facts() };
        assert_eq!(explain(&blocked), "Прокси вышел в России. Claude заморожен.");
        let waiting = Facts {
            phase: LinkPhase::Reconnecting,
            reason: "Прокси не отвечает: тайм-аут",
            frozen: vec!["Claude", "ChatGPT"],
            retry_in: Some(8),
            ..facts()
        };
        assert_eq!(explain(&waiting), "Прокси не отвечает: тайм-аут. Claude и ChatGPT заморожены. Пробуем снова через 8 с.");
        let open = explain(&Facts { phase: LinkPhase::Reconnecting, protect: false, retry_in: Some(0), ..facts() });
        assert!(open.contains("Защита от утечки выключена") && open.ends_with("Пробуем снова…"), "{open}");
        let released = explain(&Facts { phase: LinkPhase::Offline, released: true, ..facts() });
        assert!(released.contains("разморожены") && released.contains("закрытыми"), "{released}");
        assert!(explain(&Facts { on_backup: true, ..facts() }).contains("запасной «Мой»"));
    }
}
