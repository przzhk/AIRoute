//! Что отвечают службы о стране выхода и какой вывод из этого следует. Без сети: только разбор и счёт голосов.

use crate::check::BLOCKED;

/// Ответ одной службы. `ai` — она на том же адресе, что и сам сервис ИИ: ему виден тот же выход.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub ai: bool,
    pub country: String,
    pub ip: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Allowed(String),
    Blocked(String),
    /// Службы расходятся: спросить ещё раз, а пока считать худшее.
    Unsettled,
    /// Никто не ответил.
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

/// Вывод по ответам. Запрещённая страна от службы на адресе сервиса ИИ или от двух сторонних закрывает связь.
/// Один сторонний «голос против» — противоречие: сначала спрашиваем ещё раз (`again` — это уже повторный опрос),
/// потом верим службе сервиса ИИ, а без неё — худшему.
pub fn judge(answers: &[Answer], again: bool) -> Verdict {
    if let Some(a) = answers.iter().find(|a| a.ai && is_blocked(&a.country)) {
        return Verdict::Blocked(a.country.clone());
    }
    let against: Vec<&Answer> = answers.iter().filter(|a| !a.ai && is_blocked(&a.country)).collect();
    let ai = answers.iter().find(|a| a.ai);
    let allowed = ai.or_else(|| answers.iter().find(|a| !is_blocked(&a.country)));
    match (against.len(), ai) {
        (0, _) => allowed.map_or(Verdict::Silent, |a| Verdict::Allowed(a.country.clone())),
        (1, Some(ai)) if again => Verdict::Allowed(ai.country.clone()),
        (1, _) if !again && allowed.is_some() => Verdict::Unsettled,
        _ => Verdict::Blocked(against[0].country.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(ai: bool, country: &str) -> Answer {
        Answer { ai, country: country.into(), ip: "192.0.2.1".into() }
    }

    #[test]
    fn codes_are_two_letters_and_unknown_is_no_answer() {
        assert_eq!(code(" de\n").as_deref(), Some("DE"));
        for bad in ["", "XX", "T1", "DEU", "<html>"] {
            assert_eq!(code(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_verdict_follows_the_ai_side_and_two_others() {
        use Verdict::*;
        let (de, nl) = (|| Allowed("DE".into()), || Allowed("NL".into()));
        let ru = || Blocked("RU".into());
        for (answers, again, want) in [
            (vec![], false, Silent),
            (vec![a(true, "DE")], false, de()),
            (vec![a(false, "NL")], false, nl()),
            (vec![a(false, "NL"), a(true, "DE")], false, de()),
            (vec![a(true, "RU"), a(false, "DE"), a(false, "DE")], false, ru()),
            (vec![a(true, "DE"), a(true, "RU")], false, ru()),
            (vec![a(true, "DE"), a(false, "RU"), a(false, "RU")], false, ru()),
            (vec![a(true, "DE"), a(false, "RU"), a(false, "DE")], false, Unsettled),
            (vec![a(true, "DE"), a(false, "RU"), a(false, "DE")], true, de()),
            (vec![a(false, "DE"), a(false, "RU")], false, Unsettled),
            (vec![a(false, "DE"), a(false, "RU")], true, ru()),
            (vec![a(false, "RU")], false, ru()),
        ] {
            assert_eq!(judge(&answers, again), want, "{answers:?} {again}");
        }
    }
}
