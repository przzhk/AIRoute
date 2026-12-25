//! Слова о репутации адреса. Без разметки и часов.

use crate::kit::format::list_text;
use crate::kit::when::fmt_date;
use airoute_contract::{refused, CheckItem, Finding, Gap, LinkPhase, NetKind, Network, RepPage, RepSource, Report, SourceReport, Status};

/// Как выглядит строка. «Нет данных» никогда не выглядит как «чисто».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Unknown,
}

fn plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    match (n % 10, n % 100) {
        (1, h) if h != 11 => one,
        (2..=4, h) if !(12..=14).contains(&h) => few,
        _ => many,
    }
}

/// Итог одной фразой. Пока ответили не все, говорит, сколько ответили.
pub fn summary(report: Option<&Report>) -> (String, Tone) {
    let Some(report) = report else { return ("не проверялась".into(), Tone::Unknown) };
    let (warnings, answered, all) = (report.warnings(), report.answered(), RepSource::ALL.len());
    let found = format!("{warnings} {}", plural(warnings, "предупреждение", "предупреждения", "предупреждений"));
    let replied = format!("{} {answered} из {all} источников", plural(answered, "ответил", "ответили", "ответили"));
    match (warnings, answered) {
        (0, 0) => ("ни один источник не ответил".into(), Tone::Unknown),
        (0, n) if n == all => ("предупреждений нет".into(), Tone::Good),
        (0, _) => (format!("{replied}, предупреждений в ответах нет"), Tone::Unknown),
        (_, n) if n == all => (found, Tone::Warn),
        _ => (format!("{found}, {replied}"), Tone::Warn),
    }
}

/// Почему связь ещё не знает адрес выхода.
pub fn no_address(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Off => "AIRoute выключен и не знает, с какого адреса выходит прокси. Включите его на главной.",
        LinkPhase::Starting | LinkPhase::Checking => "AIRoute проверяет прокси. Адрес появится после этого.",
        LinkPhase::Reconnecting => "Прокси не отвечает, поэтому адрес выхода неизвестен.",
        LinkPhase::Offline => "Нет интернета, поэтому адрес выхода неизвестен.",
        LinkPhase::Online | LinkPhase::Blocked => "Службы пока не назвали адрес выхода этого прокси.",
    }
}

fn gap(gap: &Gap) -> String {
    match gap {
        Gap::Timeout => "не ответил вовремя".into(),
        Gap::Unreachable => "не достучаться через прокси".into(),
        Gap::Http(code) => format!("ответил кодом {code}"),
        Gap::Limit => "суточный лимит запросов исчерпан".into(),
        Gap::Refused(why) => format!("отказал: «{why}»"),
        Gap::SelfTest => "список не прошёл проверку на пробных адресах".into(),
        Gap::Format => "ответ не разобрать".into(),
    }
}

/// Причина записи DroneBL по коду ответа (dronebl.org/classes).
fn dronebl(code: u8) -> String {
    match code {
        3 => "спам-бот в IRC".into(),
        6 => "червь или спам-бот".into(),
        7 => "бот DDoS-атак".into(),
        8..=11 | 14 => "замечен как открытый прокси".into(),
        13 => "подбор паролей".into(),
        15 => "взломанный роутер".into(),
        16 => "червь".into(),
        17 => "участник ботнета".into(),
        19 => "злоупотребления через VPN".into(),
        other => format!("другая причина, код {other}"),
    }
}

fn kind(kind: Option<NetKind>) -> &'static str {
    match kind {
        Some(NetKind::Residential) => "Домашний адрес",
        Some(NetKind::Wireless) => "Мобильная сеть",
        Some(NetKind::Hosting) => "Датацентр",
        Some(NetKind::Business) => "Сеть компании",
        None => "Тип сети неизвестен",
    }
}

fn times(n: u32) -> String {
    format!("{n} {}", plural(n as usize, "раз", "раза", "раз"))
}

fn attacks(network: &Network) -> String {
    let named = |(what, n): &(String, u32)| {
        let what = match what.as_str() {
            "login_attempt" => "попытки входа",
            "registration_attempt" => "попытки регистрации",
            "comment_spam" => "спам в комментариях",
            other => other,
        };
        format!("{what}: {n}")
    };
    let mut seen: Vec<String> = network.compromised.then(|| "адрес взломан или заражён".into()).into_iter().collect();
    seen.extend(network.attacks.iter().map(named));
    seen.join(", ")
}

/// Что база знает о сети адреса: тип, владелец, страна, пометки.
fn network(n: &Network, country: impl Fn(&str) -> String) -> String {
    let owner = [n.provider.as_str(), n.asn.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
    let mut lines = vec![[kind(n.kind).to_string(), owner].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(": ")];
    if !n.country.is_empty() {
        lines.push(format!("Страна по этой базе: {}", country(&n.country)));
    }
    let marks: Vec<&str> = [
        (n.vpn, "VPN"),
        (n.proxy, "прокси"),
        (n.tor, "выход Tor"),
        (n.hosting && n.kind != Some(NetKind::Hosting), "хостинг"),
        (n.scraper, "сбор данных с сайтов"),
    ]
    .into_iter()
    .filter_map(|(on, word)| on.then_some(word))
    .collect();
    if !marks.is_empty() {
        // оператор «TOR» повторил бы пометку
        let operator = if n.operator.is_empty() || (n.tor && n.operator.eq_ignore_ascii_case("tor")) { String::new() } else { format!(" ({})", n.operator) };
        lines.push(format!("Пометки: {}{operator}", list_text(&marks)));
    }
    if n.delisted {
        lines.push("Раньше был в базе нарушителей, сейчас снят".into());
    }
    lines.join(". ")
}

/// Ожидаемые пометки адреса прокси: не тревога, а объяснение.
pub fn explain(finding: &Finding) -> Option<&'static str> {
    let Finding::Network(n) = finding else { return None };
    if n.vpn || n.proxy || n.tor {
        Some("Таким адресом могут пользоваться многие, и чужие действия влияют на вас. Если начнутся блокировки, попросите у хостера или сервиса другой адрес.")
    } else if n.hosting || n.kind == Some(NetKind::Hosting) {
        Some("Для своего сервера это нормально. Некоторые сайты могут чаще просить такие адреса пройти проверку.")
    } else {
        None
    }
}

/// Тревожная часть ответа о сети: отдельно, чтобы тип и пометки рядом не выглядели тревогой.
pub fn activity(finding: &Finding) -> Option<String> {
    match finding {
        Finding::Network(n) if finding.warns() => Some(format!("Замечена вредоносная активность: {}", attacks(n))),
        _ => None,
    }
}

/// Строка источника.
pub fn answer(entry: &SourceReport, country: impl Fn(&str) -> String) -> (String, Tone) {
    let tone = match &entry.finding {
        Finding::NoData(_) => Tone::Unknown,
        found if found.warns() => Tone::Warn,
        _ => Tone::Good,
    };
    let text = match &entry.finding {
        Finding::NoData(why) => format!("Нет данных: {}", gap(why)),
        Finding::Network(n) => network(n, country),
        Finding::Forum { times: n, last, fresh, tor } => {
            let old = if *fresh { "" } else { ". Запись давняя" };
            let tor = if *tor { ". Отмечен как выход Tor" } else { "" };
            format!("Жалобы на спам: {}, последняя {}{old}{tor}", times(*n), fmt_date(*last))
        }
        Finding::Listed(code) if entry.source == RepSource::DroneBl => format!("В списке: {}", dronebl(*code)),
        Finding::Listed(_) => "В списке: недавно рассылали спам".into(),
        Finding::Dropped(cidr) => format!("Вся сеть этого адреса ({cidr}) в списке преступных сетей"),
        Finding::Clear => match entry.source {
            RepSource::StopForumSpam => "Жалоб нет".into(),
            RepSource::Drop => "Сеть не в списке преступных сетей".into(),
            _ => "Не в списке".into(),
        },
    };
    (text, tone)
}

/// Повторный вопрос не удался, и строка показывает прежний ответ.
pub fn retry(why: &Gap) -> String {
    format!("Повторный запрос не прошёл ({}), показан прежний ответ", gap(why))
}

/// Отметка о списке Spamhaus: его условия требуют называть источник и дату.
pub fn list_credit(date: i64) -> String {
    format!("Список Spamhaus DROP от {}, © The Spamhaus Project", fmt_date(date))
}

/// Что сделать по предупреждению и на какой странице.
pub struct Advice {
    pub text: &'static str,
    pub page: RepPage,
    pub link: &'static str,
}

/// None у строки без предупреждения: ожидаемые пометки адреса прокси действий не требуют.
pub fn advice(entry: &SourceReport) -> Option<Advice> {
    if !entry.finding.warns() {
        return None;
    }
    let (text, page, link) = match entry.source {
        RepSource::Proxycheck => (
            "Если сервер ваш, проверьте обновления, пароли и запущенные программы. Если нет, смените адрес. Если это ошибка, напишите в поддержку базы.",
            RepPage::ProxycheckContact,
            "Поддержка proxycheck.io",
        ),
        RepSource::StopForumSpam => (
            "Удаление записи можно запросить на сайте. Заявки по адресам VPN там не рассматривают.",
            RepPage::StopForumSpam,
            "Удаление из StopForumSpam",
        ),
        RepSource::DroneBl => (
            "Устраните причину и попросите убрать запись. На своём сервере проверьте, что прокси требует пароль.",
            RepPage::DroneBl,
            "Проверка адреса на dronebl.org",
        ),
        RepSource::SpamCop => ("Запись снимается сама через сутки без новых жалоб.", RepPage::SpamCop, "Запись на spamcop.net"),
        RepSource::Drop => ("Не пользуйтесь этим прокси: выберите другой.", RepPage::Spamhaus, "Проверка на spamhaus.org"),
    };
    Some(Advice { text, page, link })
}

/// Ответ сервиса ИИ на пробный запрос.
pub fn service(item: &CheckItem) -> (&'static str, Tone) {
    match item.status {
        _ if refused(item) => ("не пускает", Tone::Warn),
        Status::Ok => ("отвечает", Tone::Good),
        Status::Unknown => ("без браузера не проверить", Tone::Unknown),
        Status::Warn | Status::Fail => ("не достучаться через прокси", Tone::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(source: RepSource, finding: Finding) -> SourceReport {
        SourceReport { source, at: 0, asked: 0, finding, retry: None, list_date: None }
    }

    fn report(findings: Vec<Finding>) -> Report {
        let sources = RepSource::ALL.into_iter().zip(findings).map(|(s, f)| entry(s, f)).collect();
        Report { ip: "203.0.113.24".into(), sources, ai: None, again_at: 0 }
    }

    fn said(findings: Vec<Finding>) -> (String, Tone) {
        summary(Some(&report(findings)))
    }

    /// Пока хоть один источник молчит, «предупреждений нет» без оговорки не говорится.
    #[test]
    fn the_summary_never_turns_no_data_into_clean() {
        let clear = || Finding::Clear;
        let silent = || Finding::NoData(Gap::Timeout);
        assert_eq!(said((0..5).map(|_| clear()).collect()), ("предупреждений нет".into(), Tone::Good));
        assert_eq!(said(vec![clear(), clear(), clear(), silent(), silent()]), ("ответили 3 из 5 источников, предупреждений в ответах нет".into(), Tone::Unknown));
        assert_eq!(said(vec![clear()]), ("ответил 1 из 5 источников, предупреждений в ответах нет".into(), Tone::Unknown));
        assert_eq!(said((0..5).map(|_| silent()).collect()), ("ни один источник не ответил".into(), Tone::Unknown));
        assert_eq!(said(vec![clear(), clear(), Finding::Listed(8), clear(), clear()]), ("1 предупреждение".into(), Tone::Warn));
        assert_eq!(said(vec![silent(), clear(), Finding::Listed(8), Finding::Listed(2), silent()]), ("2 предупреждения, ответили 3 из 5 источников".into(), Tone::Warn));
        assert_eq!(summary(None), ("не проверялась".into(), Tone::Unknown));
    }

    #[test]
    fn every_warning_says_what_to_do_and_expected_marks_are_quiet() {
        let marked = Network { kind: Some(NetKind::Hosting), provider: "Example Hosting".into(), asn: "AS64500".into(), vpn: true, hosting: true, operator: "ExampleVPN".into(), ..Network::default() };
        let finding = Finding::Network(marked.clone());
        let (text, tone) = answer(&entry(RepSource::Proxycheck, finding.clone()), |_| String::new());
        assert_eq!((text.as_str(), tone), ("Датацентр: Example Hosting, AS64500. Пометки: VPN (ExampleVPN)", Tone::Good));
        assert!(explain(&finding).unwrap().contains("другой адрес"));
        assert!(advice(&entry(RepSource::Proxycheck, finding)).is_none());

        let attacked = Finding::Network(Network { compromised: true, attacks: vec![("login_attempt".into(), 3)], ..marked });
        let found = report(vec![attacked, Finding::Clear, Finding::Listed(17), Finding::Listed(2), Finding::Dropped("203.0.113.0/24".into())]);
        let pages: Vec<_> = found.sources.iter().filter_map(advice).map(|a| a.page).collect();
        assert_eq!(pages, [RepPage::ProxycheckContact, RepPage::DroneBl, RepPage::SpamCop, RepPage::Spamhaus]);
        let seen = activity(&found.sources[0].finding).unwrap();
        assert!(seen.ends_with("адрес взломан или заражён, попытки входа: 3"), "{seen}");
        assert_eq!(answer(&found.sources[2], |_| String::new()).0, "В списке: участник ботнета");
    }

    /// Отказ и мёртвая связь — разное.
    #[test]
    fn an_ai_service_has_its_own_words_for_every_state() {
        let item = |status, ms| CheckItem { id: "claude".into(), name: "claude.ai".into(), status, text: String::new(), ms };
        let words: Vec<_> = [item(Status::Fail, Some(9)), item(Status::Fail, None), item(Status::Unknown, Some(9)), item(Status::Ok, Some(9))].iter().map(|i| service(i).0).collect();
        assert_eq!(words, ["не пускает", "не достучаться через прокси", "без браузера не проверить", "отвечает"]);
    }
}
