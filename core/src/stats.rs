//! Счётчики трафика и журнал соединений релея.

use crate::lock;
use crate::route::host_of;
use airoute_contract::{ConnLog, HostStat, Stats};
use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Сколько последних соединений помнит журнал: столько показывает окно.
const LOG_ROWS: usize = 150;

/// Строка об этом адресе на сейчас; остальное пусто.
fn row_now(target: &str) -> ConnLog {
    ConnLog { ts: chrono::Utc::now().timestamp_millis(), host: target.to_string(), via: String::new(), up: 0, down: 0, ms: 0, error: None }
}

#[derive(Default)]
pub struct Counters {
    hosts: Mutex<HashMap<String, Arc<Site>>>,
    log: Mutex<VecDeque<ConnLog>>,
    pub active: AtomicU64,
    pub total_up: AtomicU64,
    pub total_down: AtomicU64,
    revision: AtomicU64,
}

/// Числа по одному сайту. Атомики: открытое соединение досчитывает байты без замка на каждую порцию.
#[derive(Default)]
struct Site {
    up: AtomicU64,
    down: AtomicU64,
    conns: AtomicU64,
    errors: AtomicU64,
}

/// Открытое соединение: считает его трафик, пока оно живо.
pub struct OpenGuard<'a> {
    counters: &'a Counters,
    site: Arc<Site>,
}

impl OpenGuard<'_> {
    pub fn add(&self, up: u64, down: u64) {
        self.counters.add(&self.site, up, down);
    }

    /// Соединение закрылось: строка в журнал. `up` и `down` — за всё соединение, они уже посчитаны через `add`.
    pub fn close(self, target: &str, via: &str, up: u64, down: u64, dur: Duration) {
        let counters = self.counters;
        drop(self);
        counters.journal(target, via, up, down, dur, None);
    }
}

impl Drop for OpenGuard<'_> {
    fn drop(&mut self) {
        self.counters.active.fetch_sub(1, Ordering::Relaxed);
        self.counters.changed();
    }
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

impl Counters {
    /// Растёт при каждом изменении счётчиков: по нему видно, нужен ли новый снимок.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    fn changed(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn open(&self, target: &str) -> OpenGuard<'_> {
        let site = self.site(target);
        site.conns.fetch_add(1, Ordering::Relaxed);
        self.active.fetch_add(1, Ordering::Relaxed);
        self.changed();
        OpenGuard { counters: self, site }
    }

    /// Соединение, о котором всё известно сразу: в основном не открывшееся.
    pub fn record(&self, target: &str, via: &str, up: u64, down: u64, dur: Duration, error: Option<String>) {
        let site = self.site(target);
        site.conns.fetch_add(1, Ordering::Relaxed);
        site.errors.fetch_add(u64::from(error.is_some()), Ordering::Relaxed);
        self.add(&site, up, down);
        self.journal(target, via, up, down, dur, error);
    }

    fn site(&self, target: &str) -> Arc<Site> {
        let name = site_of(target);
        lock(&self.hosts).entry(name).or_default().clone()
    }

    fn add(&self, site: &Site, up: u64, down: u64) {
        site.up.fetch_add(up, Ordering::Relaxed);
        site.down.fetch_add(down, Ordering::Relaxed);
        self.total_up.fetch_add(up, Ordering::Relaxed);
        self.total_down.fetch_add(down, Ordering::Relaxed);
        self.changed();
    }

    fn journal(&self, target: &str, via: &str, up: u64, down: u64, dur: Duration, error: Option<String>) {
        // строка собирается до блокировки: под ней только вставка
        let row = ConnLog { via: via.to_string(), up, down, ms: dur.as_millis() as u64, error, ..row_now(target) };
        self.add_row(&mut lock(&self.log), row);
    }

    /// Адрес, который релей отклонил сам. Это не сбой и не сайт, прошедший через прокси, поэтому в счётчики
    /// сайтов не идёт, а в журнале у адреса одна строка: бесконечные повторы телеметрии не вытесняют настоящие.
    pub fn refused(&self, target: &str, why: &str) {
        let row = ConnLog { error: Some(why.to_string()), ..row_now(target) };
        let mut log = lock(&self.log);
        log.retain(|old| old.host != row.host || old.error != row.error);
        self.add_row(&mut log, row);
    }

    fn add_row(&self, log: &mut VecDeque<ConnLog>, row: ConnLog) {
        log.push_front(row);
        log.truncate(LOG_ROWS);
        self.changed();
    }

    pub fn snapshot(&self) -> Stats {
        let read = |n: &AtomicU64| n.load(Ordering::Relaxed);
        let row = |(host, s): (&String, &Arc<Site>)| HostStat { host: host.clone(), up: read(&s.up), down: read(&s.down), conns: read(&s.conns), errors: read(&s.errors) };
        let mut hosts: Vec<HostStat> = lock(&self.hosts).iter().map(row).collect();
        hosts.sort_by_key(|h| Reverse(h.up + h.down));
        Stats {
            active: self.active.load(Ordering::Relaxed),
            total_up: self.total_up.load(Ordering::Relaxed),
            total_down: self.total_down.load(Ordering::Relaxed),
            hosts,
            log: lock(&self.log).iter().cloned().collect(),
        }
    }

    pub fn reset(&self) {
        // строки открытых соединений остаются: они досчитывают в них дальше
        lock(&self.hosts).retain(|_, site| {
            let open = Arc::strong_count(site) as u64 - 1;
            for (n, value) in [(&site.up, 0), (&site.down, 0), (&site.errors, 0), (&site.conns, open)] {
                n.store(value, Ordering::Relaxed);
            }
            open > 0
        });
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
        let s = Counters::default();
        s.record("claude.ai:443", "P", 1, 2, Duration::ZERO, None);
        // настоящая ошибка того же адреса — другая строка, повторы отказов её не трогают
        s.record("a.claude.ai:443", "", 0, 0, Duration::ZERO, Some("сбой".into()));
        for _ in 0..LOG_ROWS * 2 {
            let before = s.revision();
            s.refused("a.claude.ai:443", "отклонён");
            s.refused("bzr.openai.com:443", "отклонён");
            assert!(s.revision() > before);
        }
        let rows = |s: &Counters| s.snapshot().log.iter().map(|r| (r.host.clone(), r.error.clone().unwrap_or_default())).collect::<Vec<_>>();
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
