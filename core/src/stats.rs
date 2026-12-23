//! Счётчики трафика и журнал соединений релея.

use crate::lock;
use crate::route::host_of;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Сколько последних соединений помнит журнал: столько показывает окно.
const LOG_ROWS: usize = 150;

#[derive(Clone, Debug, Serialize)]
pub struct ConnLog {
    pub ts: i64,
    pub host: String,
    pub via: String,
    pub up: u64,
    pub down: u64,
    pub ms: u64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct HostStat {
    pub host: String,
    pub up: u64,
    pub down: u64,
    pub conns: u64,
    pub errors: u64,
}

#[derive(Default)]
pub struct Stats {
    hosts: Mutex<HashMap<String, HostStat>>,
    log: Mutex<VecDeque<ConnLog>>,
    pub active: AtomicU64,
    pub total_up: AtomicU64,
    pub total_down: AtomicU64,
    revision: AtomicU64,
}

pub struct OpenGuard<'a>(&'a Stats);
impl Drop for OpenGuard<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::Relaxed);
        self.0.changed();
    }
}

#[derive(Serialize)]
pub struct Snapshot {
    pub active: u64,
    pub total_up: u64,
    pub total_down: u64,
    pub hosts: Vec<HostStat>,
    pub log: Vec<ConnLog>,
}

/// Зоны, где под одним именем живут чужие друг другу службы: «amazonaws.com» или «google.com» ни о чём не говорят,
/// поэтому такие адреса показываются целиком.
const SHARED_ZONES: [&str; 11] = [
    "amazonaws.com", "awswaf.com", "azureedge.net", "cloudflarestorage.com", "google.com", "gstatic.com",
    "pa.googleapis.com", "run.app", "sentry.io", "usercontent.goog", "windows.net",
];

/// Отрезает порт и сводит поддомены к основному адресу: api.anthropic.com -> anthropic.com.
fn site_of(target: &str) -> String {
    let host = host_of(target);
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_string();
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 2 {
        if SHARED_ZONES.iter().any(|zone| host.strip_suffix(zone).is_some_and(|rest| rest.ends_with('.'))) {
            return host.to_string();
        }
        let tail2 = parts[parts.len() - 2..].join(".");
        // googleapis.com и похожие оставляем с третьим уровнем
        if ["googleapis.com", "co.uk", "com.ru", "github.com", "githubusercontent.com"].contains(&tail2.as_str()) {
            return parts[parts.len() - 3..].join(".");
        }
        return tail2;
    }
    host.to_string()
}

impl Stats {
    /// Растёт при каждом изменении счётчиков: по нему видно, нужен ли новый снимок.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn open(&self) -> OpenGuard<'_> {
        self.active.fetch_add(1, Ordering::Relaxed);
        self.changed();
        OpenGuard(self)
    }

    pub fn record(&self, target: &str, via: &str, up: u64, down: u64, dur: Duration, error: Option<String>) {
        self.total_up.fetch_add(up, Ordering::Relaxed);
        self.total_down.fetch_add(down, Ordering::Relaxed);
        self.count_site(site_of(target), up, down, error.is_some());
        // строка собирается до блокировки: под ней только вставка
        let row = ConnLog {
            ts: chrono::Utc::now().timestamp_millis(),
            host: target.to_string(),
            via: via.to_string(),
            up,
            down,
            ms: dur.as_millis() as u64,
            error,
        };
        let mut log = lock(&self.log);
        log.push_front(row);
        log.truncate(LOG_ROWS);
        drop(log);
        self.changed();
    }

    /// Адрес, который релей отклонил сам. Это не сбой и не сайт, прошедший через прокси, поэтому в счётчики
    /// сайтов не идёт, а в журнале у адреса одна строка: бесконечные повторы телеметрии не вытесняют настоящие.
    pub fn refused(&self, target: &str, why: &str) {
        let row = ConnLog {
            ts: chrono::Utc::now().timestamp_millis(),
            host: target.to_string(),
            via: String::new(),
            up: 0,
            down: 0,
            ms: 0,
            error: Some(why.to_string()),
        };
        let mut log = lock(&self.log);
        log.retain(|old| old.host != row.host || old.error != row.error);
        log.push_front(row);
        log.truncate(LOG_ROWS);
        drop(log);
        self.changed();
    }

    fn count_site(&self, site: String, up: u64, down: u64, failed: bool) {
        let mut hosts = lock(&self.hosts);
        let e = hosts.entry(site.clone()).or_insert_with(|| HostStat { host: site, ..Default::default() });
        e.up += up;
        e.down += down;
        e.conns += 1;
        e.errors += u64::from(failed);
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut hosts: Vec<HostStat> = lock(&self.hosts).values().cloned().collect();
        hosts.sort_by_key(|h| Reverse(h.up + h.down));
        Snapshot {
            active: self.active.load(Ordering::Relaxed),
            total_up: self.total_up.load(Ordering::Relaxed),
            total_down: self.total_down.load(Ordering::Relaxed),
            hosts,
            log: lock(&self.log).iter().cloned().collect(),
        }
    }

    pub fn reset(&self) {
        lock(&self.hosts).clear();
        lock(&self.log).clear();
        self.total_up.store(0, Ordering::Relaxed);
        self.total_down.store(0, Ordering::Relaxed);
        self.changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_of_strips_port_and_subdomains_and_keeps_ip_and_listed_suffixes() {
        for (target, want) in [
            ("api.anthropic.com:443", "anthropic.com"),
            ("anthropic.com", "anthropic.com"),
            ("localhost:80", "localhost"),
            ("10.1.2.3:443", "10.1.2.3"),
            ("[2001:db8::1]:443", "2001:db8::1"),
            ("a.b.googleapis.com:443", "b.googleapis.com"),
            ("x.y.co.uk:443", "y.co.uk"),
            ("www.shop.com.ru", "shop.com.ru"),
            ("api.github.com:443", "api.github.com"),
            ("raw.a.githubusercontent.com:443", "a.githubusercontent.com"),
            ("api.anthropic.com.:443", "anthropic.com"),
        ] {
            assert_eq!(site_of(target), want, "{target}");
        }
    }

    #[test]
    fn refused_hosts_keep_one_row_each_and_do_not_push_out_real_connections() {
        let s = Stats::default();
        s.record("claude.ai:443", "P", 1, 2, Duration::ZERO, None);
        // настоящая ошибка того же адреса — другая строка, повторы отказов её не трогают
        s.record("a.claude.ai:443", "", 0, 0, Duration::ZERO, Some("сбой".into()));
        for _ in 0..LOG_ROWS * 2 {
            let before = s.revision();
            s.refused("a.claude.ai:443", "отклонён");
            s.refused("bzr.openai.com:443", "отклонён");
            assert!(s.revision() > before);
        }
        let rows = |s: &Stats| s.snapshot().log.iter().map(|r| (r.host.clone(), r.error.clone().unwrap_or_default())).collect::<Vec<_>>();
        let row = |host: &str, error: &str| (host.to_string(), error.to_string());
        let kept = [row("a.claude.ai:443", "сбой"), row("claude.ai:443", "")];
        assert_eq!(rows(&s), [&[row("bzr.openai.com:443", "отклонён"), row("a.claude.ai:443", "отклонён")][..], &kept].concat());
        // повтор переносит строку наверх
        s.refused("a.claude.ai:443", "отклонён");
        assert_eq!(rows(&s), [&[row("a.claude.ai:443", "отклонён"), row("bzr.openai.com:443", "отклонён")][..], &kept].concat());
        // таблица сайтов и объёмы — только от настоящих соединений
        let snap = s.snapshot();
        assert_eq!(snap.hosts.iter().map(|h| (h.host.as_str(), h.conns, h.errors)).collect::<Vec<_>>(), [("claude.ai", 2, 1)]);
        assert_eq!((snap.total_up, snap.total_down), (1, 2));
    }

    #[test]
    fn site_of_keeps_the_whole_name_in_shared_zones() {
        for host in [
            "openaiassets.blob.core.windows.net",
            "openaiapi-site.azureedge.net",
            "agent-stores.s3.amazonaws.com",
            "antigravity-ide-auto-updater-974169037036.us-central1.run.app",
            "gemini.google.com",
            "alkalicore-pa.clients6.google.com",
            "gemini.gstatic.com",
            "alkalimakersuiteapplets.pa.googleapis.com",
            "dd20bb891979d25aebc8bec07b2b3bbc.r2.cloudflarestorage.com",
            "o33249.ingest.us.sentry.io",
            "de5282c3ca0c.edge.sdk.awswaf.com",
            "antigravity.static.usercontent.goog",
        ] {
            assert_eq!(site_of(&format!("{host}:443")), host);
        }
        // сама зона и похожее на неё имя — как обычно
        assert_eq!((site_of("google.com:443"), site_of("www.notsentry.io:443")), ("google.com".into(), "notsentry.io".into()));
    }
}
