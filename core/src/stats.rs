//! Счётчики трафика и журнал соединений релея.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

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
pub fn site_of(target: &str) -> String {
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
        let site = site_of(target);
        {
            let mut h = self.hosts.lock().unwrap();
            let e = h.entry(site.clone()).or_insert_with(|| HostStat { host: site, ..Default::default() });
            e.up += up;
            e.down += down;
            e.conns += 1;
            if error.is_some() {
                e.errors += 1;
            }
        }
        let mut l = self.log.lock().unwrap();
        l.push_front(ConnLog {
            ts: chrono::Utc::now().timestamp_millis(),
            host: target.to_string(),
            via: via.to_string(),
            up,
            down,
            ms: dur.as_millis() as u64,
            error,
        });
        l.truncate(300);
        drop(l);
        self.changed();
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut hosts: Vec<HostStat> = self.hosts.lock().unwrap().values().cloned().collect();
        hosts.sort_by(|a, b| (b.up + b.down).cmp(&(a.up + a.down)));
        Snapshot {
            active: self.active.load(Ordering::Relaxed),
            total_up: self.total_up.load(Ordering::Relaxed),
            total_down: self.total_down.load(Ordering::Relaxed),
            hosts,
            log: self.log.lock().unwrap().iter().take(150).cloned().collect(),
        }
    }

    pub fn reset(&self) {
        self.hosts.lock().unwrap().clear();
        self.log.lock().unwrap().clear();
        self.total_up.store(0, Ordering::Relaxed);
        self.total_down.store(0, Ordering::Relaxed);
        self.changed();
    }
}
