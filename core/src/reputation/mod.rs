//! Репутация адреса выхода прокси. Спрашивает только по нажатию человека и только через релей: прямое соединение
//! или системный DNS пошли бы мимо прокси. Это сведения: ни связь, ни релей, ни заморозка от них не зависят.

mod cache;
mod parse;

use crate::check::run_probes;
use airoute_contract::{AiReport, Finding, Gap, RepSource, Report};
use cache::{askable_at, Cache, DAY};
use std::future::Future;
use std::net::IpAddr;
use std::path::Path;
use std::time::Duration;

/// Срок одного запроса.
pub const TIMEOUT: Duration = Duration::from_secs(10);
const BODY_LIMIT: usize = 64 * 1024;
/// Списки DROP весят около 100 КБ.
const LIST_LIMIT: usize = 1024 * 1024;
/// Если новый список не скачался, годится прежний не старше этого.
const LIST_KEEP: i64 = 7 * DAY;

/// Где источники. Тесты подставляют свои адреса.
pub struct Services {
    pub proxycheck: String,
    pub forum: String,
    /// DNS по HTTPS: им спрашиваются DroneBL и SpamCop.
    pub dns: String,
    pub drop: String,
}

impl Default for Services {
    fn default() -> Self {
        Services {
            proxycheck: "https://proxycheck.io".into(),
            forum: "https://api.stopforumspam.org".into(),
            dns: "https://dns.google".into(),
            drop: "https://www.spamhaus.org".into(),
        }
    }
}

/// О чём спрашивать.
pub struct Subject<'a> {
    pub ip: &'a str,
    /// Страна этого адреса по связи: для строк о сервисах ИИ.
    pub country: &'a str,
    /// Ключ proxycheck.io; пусто — без ключа.
    pub key: &'a str,
}

/// Известное об адресе. Только чтение файла: сеть не трогается.
pub fn peek(dir: &Path, ip: &str, now: i64) -> Option<Report> {
    Cache::load(dir).report(ip, now)
}

/// Ключ сменился: прежние отказы proxycheck.io забываются.
pub fn forget_refusals(dir: &Path) {
    Cache::update(dir, Cache::forget_refusals);
}

/// Ключ proxycheck.io идёт в адрес запроса, поэтому берутся только знаки, из которых он состоит.
pub fn clean_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    // короче восьми знаков не бывает, а последние четыре окно показывает
    if (key.is_empty() || (8..=64).contains(&key.len())) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Ok(key.into())
    } else {
        Err("Это не похоже на ключ proxycheck.io: в нём только латинские буквы, цифры и дефисы.".into())
    }
}

/// Тело ответа не длиннее `limit`. Ошибки reqwest несут адрес запроса вместе с ключом, поэтому наружу их текст не идёт.
async fn get(cl: &reqwest::Client, url: &str, limit: usize) -> Result<(u16, Vec<u8>), Gap> {
    let failed = |e: reqwest::Error| if e.is_timeout() { Gap::Timeout } else { Gap::Unreachable };
    let mut response = cl.get(url).send().await.map_err(failed)?;
    let code = response.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > limit {
            return Err(Gap::Format);
        }
        body.extend_from_slice(&chunk);
    }
    Ok((code, body))
}

async fn ask_proxycheck(cl: &reqwest::Client, base: &str, ip: IpAddr, key: &str) -> Result<Finding, Gap> {
    let key = if key.is_empty() { String::new() } else { format!("&key={key}") };
    // tag=0: просим не сохранять запрос
    let (code, body) = get(cl, &format!("{base}/v3/{ip}?ver=24-June-2026&tag=0{key}"), BODY_LIMIT).await?;
    parse::proxycheck(code, &body)
}

async fn ask_forum(cl: &reqwest::Client, base: &str, ip: IpAddr, now: i64) -> Result<Finding, Gap> {
    let (code, body) = get(cl, &format!("{base}/api?ip={ip}&json"), BODY_LIMIT).await?;
    parse::forum(code, &body, now)
}

async fn look_up(cl: &reqwest::Client, base: &str, zone: &str, ip: IpAddr) -> Result<Option<u8>, Gap> {
    let name = parse::reverse_name(ip);
    let (code, body) = get(cl, &format!("{base}/resolve?name={name}.{zone}&type=A"), BODY_LIMIT).await?;
    parse::dns(code, &body)
}

/// Список обязан находить пробный адрес и не находить соседний, иначе его «нет» ничего не значит.
/// Пока проверка не пройдена, адрес прокси списку не называется.
async fn self_test(cl: &reqwest::Client, base: &str, zone: &str, v6: bool) -> Result<(), Gap> {
    let [listed, absent]: [IpAddr; 2] = [2, 1].map(|n| {
        let v4 = std::net::Ipv4Addr::new(127, 0, 0, n);
        if v6 {
            v4.to_ipv6_mapped().into()
        } else {
            v4.into()
        }
    });
    match tokio::join!(look_up(cl, base, zone, listed), look_up(cl, base, zone, absent)) {
        (Ok(Some(_)), Ok(None)) => Ok(()),
        (Err(gap), _) | (_, Err(gap)) if gap != Gap::Format => Err(gap),
        _ => Err(Gap::SelfTest),
    }
}

/// Второе значение — список только что прошёл проверку.
async fn ask_dns(cl: &reqwest::Client, base: &str, zone: &str, ip: IpAddr, tested: bool) -> (Result<Finding, Gap>, bool) {
    if !tested {
        if let Err(gap) = self_test(cl, base, zone, ip.is_ipv6()).await {
            return (Err(gap), false);
        }
    }
    let found = look_up(cl, base, zone, ip).await.map(|code| code.map_or(Finding::Clear, Finding::Listed));
    (found, !tested)
}

struct DropAnswer {
    finding: Finding,
    /// Дата списка.
    date: i64,
    /// Список только что скачан.
    fresh: bool,
}

/// Список DROP сверяется здесь же: адрес никому не называется. Скачивается не чаще раза в сутки.
async fn ask_drop(cl: &reqwest::Client, base: &str, dir: &Path, ip: IpAddr, downloaded: Option<i64>, now: i64) -> Result<DropAnswer, Gap> {
    let name = drop_file(ip);
    let path = dir.join(format!("spamhaus-{name}"));
    let stored = downloaded.filter(|at| now - at < LIST_KEEP).and_then(|at| {
        let list = parse::drop_list(&std::fs::read(&path).ok()?).ok()?;
        Some((at, list))
    });
    let (list, fresh) = match stored {
        Some((at, list)) if now - at < DAY => (list, false),
        stored => {
            let got = match get(cl, &format!("{base}/drop/{name}"), LIST_LIMIT).await {
                Ok((200, body)) => parse::drop_list(&body).map(|list| (list, body)),
                Ok((code, _)) => Err(Gap::Http(code)),
                Err(gap) => Err(gap),
            };
            match (got, stored) {
                (Ok((list, body)), _) => (list, crate::owned::write_atomic(&path, &body).is_ok()),
                (Err(_), Some((_, list))) => (list, false),
                (Err(gap), None) => return Err(gap),
            }
        }
    };
    let (date, blocks) = list;
    let finding = blocks.iter().find(|b| b.holds(ip)).map_or(Finding::Clear, |b| Finding::Dropped(b.cidr.clone()));
    Ok(DropAnswer { finding, date, fresh })
}

fn drop_file(ip: IpAddr) -> &'static str {
    if ip.is_ipv4() {
        "drop_v4.json"
    } else {
        "drop_v6.json"
    }
}

/// Спросить, только если пора: невостребованный запрос не начинается.
async fn when<T>(due: bool, ask: impl Future<Output = T>) -> Option<T> {
    if due {
        Some(ask.await)
    } else {
        None
    }
}

/// Два нажатия подряд не должны спросить одно и то же дважды.
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const DRONEBL: &str = "dnsbl.dronebl.org";
const SPAMCOP: &str = "bl.spamcop.net";

/// Спросить всех, кого пора, и вернуть всё известное об адресе. `cl` ходит через релей; `unchanged` отвечает,
/// тот ли ещё прокси и адрес: иначе ответы сервисов ИИ пришли бы уже через другой выход.
pub async fn check(
    dir: &Path,
    at: &Services,
    cl: &reqwest::Client,
    subject: &Subject<'_>,
    now: i64,
    unchanged: impl FnOnce() -> bool,
) -> Result<Report, String> {
    let ip: IpAddr = subject
        .ip
        .parse()
        .ok()
        .filter(|ip| parse::is_public(*ip))
        .ok_or_else(|| format!("Адрес {} не из интернета: проверять его нечем.", subject.ip))?;
    let _turn = ONE.lock().await;
    let cache = Cache::load(dir);
    let record = cache.record(subject.ip);
    let due = |source| record.source(source).is_none_or(|e| askable_at(e) <= now);
    let family = if ip.is_ipv6() { 6 } else { 4 };
    let [dronebl_test, spamcop_test] = [DRONEBL, SPAMCOP].map(|zone| format!("{zone}/{family}"));
    let tested = |key: &str| cache.selftests.get(key).is_some_and(|at| now - at < DAY);

    let (proxycheck, forum, dronebl, spamcop, drop, ai) = tokio::join!(
        when(due(RepSource::Proxycheck), ask_proxycheck(cl, &at.proxycheck, ip, subject.key)),
        when(due(RepSource::StopForumSpam), ask_forum(cl, &at.forum, ip, now)),
        when(due(RepSource::DroneBl), ask_dns(cl, &at.dns, DRONEBL, ip, tested(&dronebl_test))),
        when(due(RepSource::SpamCop), ask_dns(cl, &at.dns, SPAMCOP, ip, tested(&spamcop_test))),
        when(due(RepSource::Drop), ask_drop(cl, &at.drop, dir, ip, cache.lists.get(drop_file(ip)).copied(), now)),
        when(record.ai_askable_at() <= now, run_probes(cl, subject.country)),
    );
    if !unchanged() {
        return Err("Пока шла проверка, прокси сменился. Нажмите «Проверить» ещё раз.".into());
    }

    Cache::update(dir, |cache| {
        let mut record = cache.record(subject.ip);
        let mut put = |source, found: Result<Finding, Gap>, date| record.put(source, found.unwrap_or_else(Finding::NoData), date, now);
        if let Some(found) = proxycheck {
            put(RepSource::Proxycheck, found, None);
        }
        if let Some(found) = forum {
            put(RepSource::StopForumSpam, found, None);
        }
        for (source, answer, test) in [(RepSource::DroneBl, dronebl, dronebl_test), (RepSource::SpamCop, spamcop, spamcop_test)] {
            if let Some((found, passed)) = answer {
                if passed {
                    cache.selftests.insert(test, now);
                }
                put(source, found, None);
            }
        }
        match drop {
            Some(Ok(answer)) => {
                if answer.fresh {
                    cache.lists.insert(drop_file(ip).into(), now);
                }
                put(RepSource::Drop, Ok(answer.finding), Some(answer.date));
            }
            Some(Err(gap)) => put(RepSource::Drop, Err(gap), None),
            None => {}
        }
        if let Some(items) = ai {
            record.ai = Some(AiReport { at: now, items: items.into() });
        }
        cache.keep(record, now);
        cache.report(subject.ip, now)
    })
    .ok_or_else(|| "Спрашивать пока нечего: попробуйте позже.".into())
}

#[cfg(test)]
mod tests;
