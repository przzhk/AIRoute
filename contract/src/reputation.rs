//! Репутация адреса выхода прокси: что о нём говорят чужие базы и что видно у сервисов ИИ.
//! Три ответа у каждого источника: найдено, не найдено, нет данных. «Нет данных» чистым не считается.

use crate::{CheckItem, LinkPhase, Status};
use serde::{Deserialize, Serialize};

/// Адрес выхода, если связь назвала его именно для работающего прокси. Пока идёт проверка или связи нет,
/// в состоянии может стоять адрес прежнего.
pub fn exit_address<'a>(phase: LinkPhase, ip: &'a str, country: &str) -> Option<&'a str> {
    (matches!(phase, LinkPhase::Online | LinkPhase::Blocked) && !country.is_empty() && !ip.is_empty()).then_some(ip)
}

/// Отказ сервиса по стране или правилу. Строка с Fail без времени ответа значит другое: до сервиса не достучались.
pub fn refused(item: &CheckItem) -> bool {
    item.status == Status::Fail && item.ms.is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepSource {
    Proxycheck,
    StopForumSpam,
    DroneBl,
    SpamCop,
    Drop,
}

impl RepSource {
    /// Все источники в том порядке, в котором их показывает окно.
    pub const ALL: [RepSource; 5] = [RepSource::Proxycheck, RepSource::StopForumSpam, RepSource::DroneBl, RepSource::SpamCop, RepSource::Drop];

    pub fn name(self) -> &'static str {
        match self {
            RepSource::Proxycheck => "proxycheck.io",
            RepSource::StopForumSpam => "StopForumSpam",
            RepSource::DroneBl => "DroneBL",
            RepSource::SpamCop => "SpamCop",
            RepSource::Drop => "Spamhaus DROP",
        }
    }
}

/// Почему от источника нет ответа.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Gap {
    Timeout,
    Unreachable,
    Http(u16),
    /// Суточный лимит запросов: до следующих суток по UTC не спрашиваем.
    Limit,
    /// Служба отказала и объяснила почему своими словами.
    Refused(String),
    /// Список не прошёл проверку на пробных адресах: его «не найден» ничего не значит.
    SelfTest,
    /// Ответ не того вида, что ожидался.
    Format,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NetKind {
    Residential,
    Wireless,
    Hosting,
    Business,
}

/// Что proxycheck.io знает об адресе. Пометки VPN, прокси и хостинга у адреса прокси ожидаемы.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub kind: Option<NetKind>,
    pub provider: String,
    pub asn: String,
    /// Код страны по этой базе: она может расходиться с Cloudflare.
    pub country: String,
    pub vpn: bool,
    pub tor: bool,
    pub proxy: bool,
    pub hosting: bool,
    pub compromised: bool,
    pub scraper: bool,
    /// Известный оператор VPN или Tor.
    pub operator: String,
    /// Замеченные атаки: вид и сколько раз.
    pub attacks: Vec<(String, u32)>,
    /// Адрес был в базе и снят.
    pub delisted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Finding {
    Network(Network),
    /// Жалобы на спам с форумов. `fresh` — последняя не старше 90 дней.
    Forum { times: u32, last: i64, fresh: bool, tor: bool },
    /// Есть в DNS-списке: код записи (последнее число ответа).
    Listed(u8),
    /// Сеть адреса в списке преступных сетей: какая.
    Dropped(String),
    /// В базе или списке адреса нет.
    Clear,
    NoData(Gap),
}

impl Finding {
    /// Повод для предупреждения, а не ожидаемая пометка адреса прокси.
    pub fn warns(&self) -> bool {
        match self {
            Finding::Network(n) => n.compromised || !n.attacks.is_empty(),
            Finding::Forum { fresh, .. } => *fresh,
            Finding::Listed(_) | Finding::Dropped(_) => true,
            Finding::Clear | Finding::NoData(_) => false,
        }
    }

    pub fn answered(&self) -> bool {
        !matches!(self, Finding::NoData(_))
    }
}

/// Последний ответ одного источника.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceReport {
    pub source: RepSource,
    /// Когда получен ответ, мс с 1970.
    pub at: i64,
    /// Когда спрашивали в последний раз.
    pub asked: i64,
    pub finding: Finding,
    /// Повторный вопрос не удался, и показан прежний ответ.
    pub retry: Option<Gap>,
    /// Дата списка Spamhaus, с ним сверялся адрес, мс с 1970.
    pub list_date: Option<i64>,
}

/// Ответы самих сервисов ИИ на пробный запрос без входа.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiReport {
    pub at: i64,
    pub items: Vec<CheckItem>,
}

/// Всё, что известно об одном адресе.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub ip: String,
    pub sources: Vec<SourceReport>,
    pub ai: Option<AiReport>,
    /// С какого момента нажатие снова кого-то спросит, мс с 1970.
    pub again_at: i64,
}

impl Report {
    pub fn source(&self, source: RepSource) -> Option<&SourceReport> {
        self.sources.iter().find(|s| s.source == source)
    }

    /// Сколько источников ответили по существу.
    pub fn answered(&self) -> usize {
        self.sources.iter().filter(|s| s.finding.answered()).count()
    }

    /// Предупреждения источников и отказы сервисов ИИ.
    pub fn warnings(&self) -> usize {
        let ai = self.ai.iter().flat_map(|a| &a.items).filter(|i| refused(i)).count();
        self.sources.iter().filter(|s| s.finding.warns()).count() + ai
    }
}

/// Что окно узнаёт о репутации. Ключ proxycheck.io целиком в окно не уходит.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reputation {
    /// Об адресе, который связь знает сейчас; None, пока его не проверяли.
    pub report: Option<Report>,
    /// Последние знаки сохранённого ключа; пусто, если ключа нет.
    pub key_tail: String,
}

/// Страницы, которые открывает окно репутации. Адреса зашиты здесь: окно не может открыть чужую ссылку.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RepPage {
    DroneBl,
    SpamCop,
    StopForumSpam,
    Spamhaus,
    ProxycheckContact,
    ProxycheckKey,
}

impl RepPage {
    /// Адрес прокси в ссылку не подставляется: страницу открывает браузер, и человек вписывает адрес там сам.
    pub fn url(self) -> &'static str {
        match self {
            RepPage::DroneBl => "https://dronebl.org/lookup",
            RepPage::SpamCop => "https://www.spamcop.net/bl.shtml",
            RepPage::StopForumSpam => "https://www.stopforumspam.com/removal",
            RepPage::Spamhaus => "https://check.spamhaus.org/",
            RepPage::ProxycheckContact => "https://proxycheck.io/contact",
            RepPage::ProxycheckKey => "https://proxycheck.io/",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(source: RepSource, finding: Finding) -> SourceReport {
        SourceReport { source, at: 1, asked: 1, finding, retry: None, list_date: None }
    }

    fn item(status: Status, ms: Option<u64>) -> CheckItem {
        CheckItem { id: "claude".into(), name: "claude.ai".into(), status, text: String::new(), ms }
    }

    #[test]
    fn the_address_is_known_only_while_the_link_vouches_for_it() {
        use LinkPhase::*;
        for phase in [Off, Starting, Online, Checking, Reconnecting, Offline, Blocked] {
            let want = matches!(phase, Online | Blocked).then_some("203.0.113.5");
            assert_eq!(exit_address(phase, "203.0.113.5", "NL"), want, "{phase:?}");
        }
        assert_eq!(exit_address(Online, "203.0.113.5", ""), None);
        assert_eq!(exit_address(Online, "", "NL"), None);
    }

    /// Нет данных не входит ни в ответы, ни в предупреждения; недоступный сервис ИИ — не отказ.
    #[test]
    fn counting_keeps_no_data_apart_from_clean() {
        let attacked = Network { attacks: vec![("login_attempt".into(), 1)], ..Network::default() };
        let report = Report {
            ip: "203.0.113.5".into(),
            sources: vec![
                source(RepSource::Proxycheck, Finding::Network(attacked)),
                source(RepSource::StopForumSpam, Finding::Forum { times: 3, last: 0, fresh: false, tor: false }),
                source(RepSource::DroneBl, Finding::Clear),
                source(RepSource::SpamCop, Finding::NoData(Gap::Timeout)),
            ],
            ai: Some(AiReport { at: 1, items: vec![item(Status::Fail, Some(10)), item(Status::Fail, None), item(Status::Unknown, Some(5))] }),
            again_at: 0,
        };
        assert_eq!((report.answered(), report.warnings()), (3, 2));
    }

    #[test]
    fn a_hosting_or_vpn_mark_is_not_a_warning() {
        let marked = Network { kind: Some(NetKind::Hosting), vpn: true, proxy: true, tor: true, hosting: true, scraper: true, ..Network::default() };
        assert!(!Finding::Network(marked).warns());
        assert!(Finding::Network(Network { compromised: true, ..Network::default() }).warns());
    }

    #[test]
    fn finding_and_page_names_on_the_wire() {
        crate::roundtrip(Finding::NoData(Gap::Http(503)), json!({"noData": {"http": 503}}));
        crate::roundtrip(Finding::Clear, json!("clear"));
        crate::roundtrip(Finding::Listed(8), json!({"listed": 8}));
        crate::roundtrip(RepSource::StopForumSpam, json!("stopforumspam"));
        crate::roundtrip(RepPage::ProxycheckKey, json!("proxycheckKey"));
    }
}
