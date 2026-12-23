//! Счётчики трафика и журнал соединений релея.

use crate::lock;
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

/// Отрезает порт и сводит поддомены к основному адресу: api.anthropic.com -> anthropic.com.
fn site_of(target: &str) -> String {
    let host = target.rsplit_once(':').map(|x| x.0).unwrap_or(target).trim_matches(|c| c == '[' || c == ']');
    if host.parse::<std::net::IpAddr>().is_ok() {
        return host.to_string();
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 2 {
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
        ] {
            assert_eq!(site_of(target), want, "{target}");
        }
    }
}
