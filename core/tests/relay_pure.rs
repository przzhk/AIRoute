//! Чистые функции сетевой части: статистика, список адресов, PAC и порядок прокси.

use airoute_core::config::{normalize_domain, relay_url, Config, ProxyEntry};
use airoute_core::proxy::parse_proxy;
use airoute_core::stats::Counters;
use std::time::Duration;

#[test]
fn snapshot_sorts_by_traffic_and_returns_newest_150() {
    let s = Counters::default();
    for i in 0..400u64 {
        s.record(&format!("n{i}.example.com:443"), "p", 1, i, Duration::from_millis(i), None);
    }
    s.record("big.other.org:443", "q", 500_000, 500_000, Duration::ZERO, Some("сбой".into()));
    let snap = s.snapshot();
    assert_eq!(snap.log.len(), 150);
    assert_eq!((snap.log[0].host.as_str(), snap.log[1].host.as_str(), snap.log[149].host.as_str()), ("big.other.org:443", "n399.example.com:443", "n251.example.com:443"));
    assert_eq!((snap.log[1].via.as_str(), snap.log[1].up, snap.log[1].down, snap.log[1].ms), ("p", 1, 399, 399));
    assert_eq!(snap.hosts.iter().map(|h| h.host.as_str()).collect::<Vec<_>>(), ["other.org", "example.com"]);
    assert_eq!((snap.hosts[1].conns, snap.hosts[1].errors, snap.hosts[1].up, snap.hosts[1].down), (400, 0, 400, 79800));
    assert_eq!((snap.hosts[0].conns, snap.hosts[0].errors), (1, 1));
    assert_eq!((snap.total_up, snap.total_down), (500_400, 579_800));
}

#[test]
fn snapshot_json_keeps_its_shape() {
    let s = Counters::default();
    s.record("a.b.example.com:443", "P", 2, 3, Duration::from_millis(4), None);
    let mut v = serde_json::to_value(s.snapshot()).unwrap();
    v["log"][0]["ts"] = 0.into();
    assert_eq!(
        v.to_string(),
        r#"{"active":0,"total_up":2,"total_down":3,"hosts":[{"host":"example.com","up":2,"down":3,"conns":1,"errors":0}],"log":[{"ts":0,"host":"a.b.example.com:443","via":"P","up":2,"down":3,"ms":4,"error":null}]}"#
    );
}

#[test]
fn reset_clears_totals_hosts_log_but_not_active() {
    let s = Counters::default();
    let r0 = s.revision();
    let guard = s.open("open.example:443");
    s.record("x.test:1", "p", 1, 2, Duration::ZERO, None);
    s.reset();
    let snap = s.snapshot();
    assert_eq!((snap.active, snap.total_up, snap.total_down, snap.log.len()), (1, 0, 0, 0));
    // строка открытого соединения остаётся и считает дальше
    let hosts = || s.snapshot().hosts.iter().map(|h| (h.host.clone(), h.up, h.down, h.conns)).collect::<Vec<_>>();
    assert_eq!(hosts(), [("open.example".to_string(), 0, 0, 1)]);
    guard.add(3, 4);
    assert_eq!(hosts(), [("open.example".to_string(), 3, 4, 1)]);
    assert!(s.revision() > r0);
    let r1 = s.revision();
    assert_eq!(s.revision(), r1, "без изменений номер не растёт");
    drop(guard);
    assert_eq!(s.snapshot().active, 0);
    assert!(s.revision() > r1);
}

#[test]
fn relay_url_is_local() {
    assert_eq!(relay_url(18800), "http://127.0.0.1:18800");
}

#[test]
fn domains_are_sorted_deduplicated_and_normalised() {
    let mut c = Config::default();
    c.groups.iter_mut().for_each(|(k, v)| *v = k == "claude");
    c.presets.insert("cursor".into(), true);
    c.presets.insert("grok".into(), false);
    c.extra_domains = vec!["HTTPS://Claude.AI/new".into(), ".Zed.dev:443".into(), "*.anthropic.com".into(), "bad domain".into(), "nodot".into()];
    assert_eq!(c.domains(), [
        "accounts.x.ai", "agent-stores.s3.amazonaws.com", "agent-stores.s3.us-east-1.amazonaws.com", "agent.cvm.dev", "anthropic.com",
        "anysphere-binaries.s3.us-east-1.amazonaws.com", "auth.grokipedia.com", "auth.grokusercontent.com", "auth.x.ai", "clau.de",
        "claude.ai", "claude.app", "claude.com", "claude.dev", "claude.googleapis.com", "claude.new", "claude.site", "claudemcpcontent.com", "claudepages.dev",
        "claudeusercontent.com", "cursor-cdn.com", "cursor-marketplace.com", "cursor.blob.core.windows.net", "cursor.com", "cursor.sh",
        "cursor.so", "cursorapi.com", "cursorusercontent.com", "cursorvm.com", "grok.com", "spacexsi.com", "status.x.ai", "zed.dev",
    ]);
}

#[test]
fn pick_port_takes_the_saved_port_when_it_is_free() {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (ln, port) = tokio::runtime::Runtime::new().unwrap().block_on(airoute_core::relay::pick_port(free)).unwrap();
    assert_eq!((port, ln.local_addr().unwrap().port()), (free, free));
}

#[test]
fn normalize_domain_cases() {
    for (raw, want) in [
        ("  Example.COM  ", Some("example.com")),
        ("http://a.example.com/path?q", Some("a.example.com")),
        ("*.x.ai", Some("x.ai")),
        ("localhost:8080", Some("localhost")),
        ("Claude.AI.", Some("claude.ai")),
        ("https://claude.ai.:443/new", Some("claude.ai")),
        ("Пример.РФ", Some("пример.рф")),
        ("two words.com", None),
        ("nodot", None),
        ("", None),
    ] {
        assert_eq!(normalize_domain(raw).as_deref(), want, "{raw}");
    }
}

#[test]
fn upstream_order_cases() {
    let entry = |id: &str| ProxyEntry { id: id.into(), name: id.into(), proxy: parse_proxy("1.2.3.4:80").unwrap() };
    let ids = |c: &Config| c.upstream_order().iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    let mut c = Config::default();
    assert!(ids(&c).is_empty() && c.active_proxy().is_none());
    c.proxies = vec![entry("a"), entry("b"), entry("c")];
    c.active = "b".into();
    assert_eq!(ids(&c), ["b", "a", "c"]);
    c.failover = false;
    assert_eq!(ids(&c), ["b"]);
    assert_eq!(c.active_proxy().unwrap().id, "b");
    c.active = "gone".into();
    assert_eq!(ids(&c), ["a"]);
    // так бывает только у настроек, не прошедших load: первый прокси встречается дважды
    c.failover = true;
    assert_eq!(ids(&c), ["a", "a", "b", "c"]);
}
