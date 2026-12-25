//! Что уже спрошено: лежит рядом с настройками, чтобы перезапуск не тратил суточные лимиты.
//! Испорченный файл читается как пустой.

use airoute_contract::{AiReport, Finding, Gap, RepSource, Report, SourceReport};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;
/// Повторить по просьбе человека можно не чаще этого.
const AGAIN: i64 = 5 * MINUTE;
/// Сколько адресов помнится: прокси у человека немного.
const ADDRESSES: usize = 8;
/// Больше этого свой файл не бывает.
const FILE_LIMIT: u64 = 256 * 1024;

const FILE: &str = "reputation.json";

/// Начало следующих суток по UTC: тогда службы обнуляют суточные лимиты.
fn next_day(at: i64) -> i64 {
    (at.div_euclid(DAY) + 1) * DAY
}

/// До какого момента ответ показывается.
fn expires(e: &SourceReport) -> i64 {
    match e.finding {
        Finding::NoData(Gap::Limit) => next_day(e.at),
        Finding::NoData(_) => e.at + HOUR,
        _ => e.at + DAY,
    }
}

/// С какого момента источник можно спросить снова.
pub fn askable_at(e: &SourceReport) -> i64 {
    let limited = e.finding == Finding::NoData(Gap::Limit) || e.retry == Some(Gap::Limit);
    if limited { next_day(e.asked) } else { e.asked + AGAIN }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    pub ip: String,
    pub sources: Vec<SourceReport>,
    pub ai: Option<AiReport>,
}

impl Record {
    pub fn source(&self, source: RepSource) -> Option<&SourceReport> {
        self.sources.iter().find(|e| e.source == source)
    }

    /// Пора ли снова спрашивать сервисы ИИ.
    pub fn ai_askable_at(&self) -> i64 {
        self.ai.as_ref().map_or(0, |ai| ai.at + AGAIN)
    }

    /// Новый ответ. Неудачный повтор не стирает ещё действующий прежний: тот остаётся с пометкой.
    pub fn put(&mut self, source: RepSource, finding: Finding, list_date: Option<i64>, now: i64) {
        let old = self.sources.iter().position(|e| e.source == source).map(|i| self.sources.remove(i));
        let entry = match (&finding, old.filter(|e| e.finding.answered() && expires(e) > now)) {
            (Finding::NoData(gap), Some(old)) => SourceReport { asked: now, retry: Some(gap.clone()), ..old },
            _ => SourceReport { source, at: now, asked: now, finding, retry: None, list_date },
        };
        self.sources.push(entry);
    }

    fn ai_expires(ai: &AiReport) -> i64 {
        // не достучались — это «нет данных», и живёт оно столько же
        let silent = ai.items.iter().any(|i| i.ms.is_none());
        ai.at + if silent { HOUR } else { DAY }
    }

    /// Что показать сейчас; None, когда показывать нечего.
    fn report(&self, now: i64) -> Option<Report> {
        let sources: Vec<SourceReport> =
            RepSource::ALL.iter().filter_map(|&s| self.source(s)).filter(|e| expires(e) > now).cloned().collect();
        let ai = self.ai.clone().filter(|ai| Record::ai_expires(ai) > now);
        if sources.is_empty() && ai.is_none() {
            return None;
        }
        let next = RepSource::ALL.iter().map(|&s| self.source(s).map_or(0, askable_at)).min().unwrap_or(0);
        Some(Report { ip: self.ip.clone(), again_at: next.min(self.ai_askable_at()), sources, ai })
    }

    /// Последнее обращение: по нему выбрасываются самые давние адреса.
    fn touched(&self) -> i64 {
        self.sources.iter().map(|e| e.asked).chain(self.ai.iter().map(|a| a.at)).max().unwrap_or(0)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cache {
    addresses: Vec<Record>,
    /// Когда DNS-список прошёл проверку на пробных адресах; ключ — зона и вид адреса.
    pub selftests: BTreeMap<String, i64>,
    /// Когда скачан список DROP; ключ — имя файла.
    pub lists: BTreeMap<String, i64>,
}

/// Чтение и запись файла целиком: опрос и смена ключа не должны затирать друг друга.
static LOCK: Mutex<()> = Mutex::new(());

impl Cache {
    fn read(dir: &Path) -> Cache {
        let path = dir.join(FILE);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > FILE_LIMIT) {
            return Cache::default();
        }
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn load(dir: &Path) -> Cache {
        let _turn = crate::lock(&LOCK);
        Cache::read(dir)
    }

    /// Изменить и сохранить. Не записалось — не беда: следующий раз спросит заново.
    pub fn update<T>(dir: &Path, change: impl FnOnce(&mut Cache) -> T) -> T {
        let _turn = crate::lock(&LOCK);
        let mut cache = Cache::read(dir);
        let out = change(&mut cache);
        if let Ok(body) = serde_json::to_vec(&cache) {
            let _ = crate::owned::write_atomic(&dir.join(FILE), &body);
        }
        out
    }

    pub fn record(&self, ip: &str) -> Record {
        self.addresses.iter().find(|r| r.ip == ip).cloned().unwrap_or_else(|| Record { ip: ip.into(), ..Record::default() })
    }

    pub fn report(&self, ip: &str, now: i64) -> Option<Report> {
        self.addresses.iter().find(|r| r.ip == ip)?.report(now)
    }

    /// Вернуть изменённую запись на место и выбросить всё ненужное.
    pub fn keep(&mut self, record: Record, now: i64) {
        self.addresses.retain(|r| r.ip != record.ip);
        self.addresses.push(record);
        for r in &mut self.addresses {
            r.sources.retain(|e| expires(e) > now || askable_at(e) > now);
        }
        self.addresses.retain(|r| r.report(now).is_some());
        self.addresses.sort_by_key(|r| std::cmp::Reverse(r.touched()));
        self.addresses.truncate(ADDRESSES);
    }

    /// С новым ключом прежние отказы и лимиты proxycheck.io ничего не значат.
    pub fn forget_refusals(&mut self) {
        for r in &mut self.addresses {
            r.sources.retain(|e| e.source != RepSource::Proxycheck || (e.finding.answered() && e.retry.is_none()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: &str = "171.25.193.25";
    /// Полдень по UTC.
    const NOW: i64 = 20_812 * DAY + 12 * HOUR;

    fn record(finding: Finding) -> Record {
        let mut r = Record { ip: IP.into(), ..Record::default() };
        r.put(RepSource::DroneBl, finding, None, NOW);
        r
    }

    fn shown(r: &Record, after: i64) -> Option<SourceReport> {
        r.report(NOW + after).and_then(|r| r.source(RepSource::DroneBl).cloned())
    }

    #[test]
    fn answers_live_a_day_no_data_an_hour_a_limit_until_midnight() {
        for (finding, lives) in [
            (Finding::Clear, DAY),
            (Finding::Listed(8), DAY),
            (Finding::NoData(Gap::Timeout), HOUR),
            (Finding::NoData(Gap::Limit), 12 * HOUR),
        ] {
            let r = record(finding.clone());
            assert!(shown(&r, lives - 1).is_some(), "{finding:?}");
            assert!(shown(&r, lives).is_none(), "{finding:?}");
        }
    }

    #[test]
    fn a_repeat_waits_five_minutes_and_a_limit_the_next_day() {
        let e = shown(&record(Finding::Clear), 0).unwrap();
        assert_eq!(askable_at(&e), NOW + AGAIN);
        let e = shown(&record(Finding::NoData(Gap::Limit)), 0).unwrap();
        assert_eq!(askable_at(&e), 20_813 * DAY);
    }

    #[test]
    fn a_failed_repeat_keeps_the_answer_that_is_still_good() {
        let mut r = record(Finding::Listed(8));
        r.put(RepSource::DroneBl, Finding::NoData(Gap::Limit), None, NOW + HOUR);
        let e = shown(&r, HOUR).unwrap();
        assert_eq!((e.finding.clone(), e.at, e.asked, e.retry.clone()), (Finding::Listed(8), NOW, NOW + HOUR, Some(Gap::Limit)));
        assert_eq!(askable_at(&e), 20_813 * DAY);
        // прежний ответ устарел — остаётся честное «нет данных»
        r.put(RepSource::DroneBl, Finding::NoData(Gap::Timeout), None, NOW + DAY);
        assert_eq!(shown(&r, DAY).unwrap().finding, Finding::NoData(Gap::Timeout));
    }

    #[test]
    fn again_at_is_the_first_moment_a_press_would_ask_anybody() {
        let mut r = Record { ip: IP.into(), ..Record::default() };
        for (i, source) in RepSource::ALL.into_iter().enumerate() {
            r.put(source, Finding::Clear, None, NOW + i as i64);
        }
        r.ai = Some(AiReport { at: NOW + 100, items: vec![] });
        assert_eq!(r.report(NOW).unwrap().again_at, NOW + AGAIN);
        // источник, которого ещё не спрашивали, можно спросить сразу
        r.sources.pop();
        assert_eq!(r.report(NOW).unwrap().again_at, 0);
    }

    #[test]
    fn the_file_survives_a_restart_stays_small_and_tolerates_damage() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..ADDRESSES as i64 + 3 {
            Cache::update(dir.path(), |c| {
                let mut r = c.record(&format!("1.1.1.{i}"));
                r.put(RepSource::SpamCop, Finding::Clear, None, NOW + i);
                c.keep(r, NOW + i);
            });
        }
        let cache = Cache::load(dir.path());
        assert_eq!(cache.addresses.len(), ADDRESSES);
        assert!(cache.report("1.1.1.0", NOW + 20).is_none() && cache.report("1.1.1.10", NOW + 20).is_some());
        // через двое суток всё устарело и выбрасывается при следующей записи
        Cache::update(dir.path(), |c| c.keep(record(Finding::Clear), NOW + 2 * DAY));
        assert!(Cache::load(dir.path()).addresses.is_empty());
        for damaged in ["{\"addresses\":[{\"ip\":5}]}", "не JSON", ""] {
            std::fs::write(dir.path().join(FILE), damaged).unwrap();
            assert!(Cache::load(dir.path()).addresses.is_empty(), "{damaged}");
        }
        std::fs::write(dir.path().join(FILE), vec![b' '; FILE_LIMIT as usize + 1]).unwrap();
        assert!(Cache::load(dir.path()).addresses.is_empty());
    }

    #[test]
    fn a_new_key_forgets_refusals_but_not_answers() {
        let mut c = Cache::default();
        let mut r = Record { ip: IP.into(), ..Record::default() };
        r.put(RepSource::Proxycheck, Finding::NoData(Gap::Limit), None, NOW);
        r.put(RepSource::SpamCop, Finding::NoData(Gap::Limit), None, NOW);
        c.keep(r, NOW);
        c.forget_refusals();
        assert_eq!(c.record(IP).sources.iter().map(|e| e.source).collect::<Vec<_>>(), [RepSource::SpamCop]);
    }
}
