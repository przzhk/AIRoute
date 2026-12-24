//! Что отвечают службы о стране выхода и какой вывод из этого следует. Без сети: только разбор и счёт голосов.

use crate::check::BLOCKED;

/// Ответ одной службы. `ai` — она на том же адресе, что и сам сервис ИИ: ему виден тот же выход.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub ai: bool,
    /// Имя службы: адрес выхода сравнивают только с её же прежними ответами.
    pub from: String,
    pub country: String,
    pub ip: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Allowed(String),
    Blocked(String),
    /// Никто не назвал страну. Это не «можно»: после обрыва программы по такому ответу не размораживаются.
    Silent,
}

/// Двухбуквенный код страны; «XX» (неизвестно) и прочее не считаются ответом.
pub fn code(raw: &str) -> Option<String> {
    let raw = raw.trim().to_ascii_uppercase();
    (raw.len() == 2 && raw != "XX" && raw.bytes().all(|b| b.is_ascii_alphabetic())).then_some(raw)
}

pub fn is_blocked(country: &str) -> bool {
    BLOCKED.contains(&country)
}

/// Вывод по ответам. Службы на адресах сервисов ИИ решают: запрещённая страна хоть у одной закрывает связь, даже
/// если другая называет разрешённую (двойной стек или меняющийся выход). Остальные спрашиваются, только когда эти
/// молчат; тогда запрещённой страны от любой из них достаточно.
pub fn judge(answers: &[Answer]) -> Verdict {
    let ai = answers.iter().filter(|a| a.ai);
    let heard: Vec<&Answer> = if ai.clone().next().is_some() { ai.collect() } else { answers.iter().collect() };
    match heard.iter().find(|a| is_blocked(&a.country)) {
        Some(a) => Verdict::Blocked(a.country.clone()),
        None => heard.first().map_or(Verdict::Silent, |a| Verdict::Allowed(a.country.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(ai: bool, country: &str) -> Answer {
        Answer { ai, from: "x".into(), country: country.into(), ip: "192.0.2.1".into() }
    }

    #[test]
    fn codes_are_two_letters_and_unknown_is_no_answer() {
        assert_eq!(code(" de\n").as_deref(), Some("DE"));
        for bad in ["", "XX", "T1", "DEU", "<html>"] {
            assert_eq!(code(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_ai_side_decides_and_others_only_when_it_is_silent() {
        use Verdict::*;
        let de = || Allowed("DE".into());
        let ru = || Blocked("RU".into());
        for (answers, want) in [
            (vec![], Silent),
            (vec![a(true, "DE")], de()),
            (vec![a(true, "DE"), a(true, "RU")], ru()),
            (vec![a(false, "RU"), a(true, "DE")], de()),
            (vec![a(false, "DE")], de()),
            (vec![a(false, "RU")], ru()),
            (vec![a(false, "DE"), a(false, "RU")], ru()),
        ] {
            assert_eq!(judge(&answers), want, "{answers:?}");
        }
    }
}
