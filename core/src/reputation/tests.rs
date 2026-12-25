//! Опрос целиком через фальшивый релей: что и куда он спрашивает и что из этого запоминает.

use super::*;
use crate::check::client_via_relay;
use airoute_contract::{Network, SourceReport};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const IP: &str = "171.25.193.25";
const NOW: i64 = 1_798_200_000_000;
const MINUTE: i64 = 60_000;

/// Что релей отвечает на запрос с этой частью адреса. Первое совпадение, без него — 502.
type Rules = Vec<(&'static str, u16, String)>;

struct Relay {
    port: u16,
    /// Первые строки всех запросов.
    seen: Arc<Mutex<Vec<String>>>,
}

impl Relay {
    async fn start(rules: Rules) -> Relay {
        let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = ln.local_addr().unwrap().port();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let (log, rules) = (seen.clone(), Arc::new(rules));
        tokio::spawn(async move {
            while let Ok((mut s, _)) = ln.accept().await {
                let (log, rules) = (log.clone(), rules.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_string();
                    let (code, body) = rules.iter().find(|r| line.contains(r.0)).map_or((502, ""), |r| (r.1, r.2.as_str()));
                    log.lock().unwrap().push(line);
                    let reply = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    let _ = s.write_all(reply.as_bytes()).await;
                });
            }
        });
        Relay { port, seen }
    }

    fn client(&self) -> reqwest::Client {
        client_via_relay(self.port, Duration::from_secs(5))
    }

    /// Сколько запросов с этой частью адреса пришло с прошлого раза.
    fn took(&self, part: &str) -> usize {
        let mut seen = self.seen.lock().unwrap();
        let before = seen.len();
        seen.retain(|line| !line.contains(part));
        before - seen.len()
    }
}

/// Источники по незащищённому HTTP на несуществующих именах: достичь их можно только через релей.
fn services() -> Services {
    Services { proxycheck: "http://proxycheck.test".into(), forum: "http://forum.test".into(), dns: "http://dns.test".into(), drop: "http://drop.test".into() }
}

fn dns_listed(code: u8) -> String {
    format!(r#"{{"Status":0,"Answer":[{{"type":1,"data":"127.0.0.{code}"}}]}}"#)
}

const DNS_ABSENT: &str = r#"{"Status":3}"#;

fn list(cidr: &str) -> String {
    format!("{{\"cidr\":\"{cidr}\"}}\n{{\"type\":\"metadata\",\"timestamp\":1798160204,\"records\":1}}\n")
}

/// Всё отвечает: адрес есть в DroneBL и в DROP, чист в SpamCop и на форумах.
fn all_answer() -> Rules {
    vec![
        ("proxycheck.test/v3/", 200, format!(r#"{{"status":"ok","{IP}":{{"network":{{"type":"Business","provider":"DFRI"}},"detections":{{"tor":true}}}}}}"#)),
        ("forum.test/api", 200, r#"{"success":1,"ip":{"appears":0}}"#.into()),
        ("name=2.0.0.127.", 200, dns_listed(2)),
        ("name=1.0.0.127.", 200, DNS_ABSENT.into()),
        ("name=25.193.25.171.dnsbl.dronebl.org", 200, dns_listed(8)),
        ("name=25.193.25.171.bl.spamcop.net", 200, DNS_ABSENT.into()),
        ("drop.test/drop/drop_v4.json", 200, list("171.25.0.0/16")),
    ]
}

async fn run(dir: &Path, relay: &Relay, now: i64) -> Report {
    check(dir, &services(), &relay.client(), &Subject { ip: IP, country: "SE", key: "" }, now, || true).await.unwrap()
}

fn finding(report: &Report, source: RepSource) -> Finding {
    report.source(source).map(|s| s.finding.clone()).unwrap()
}

#[tokio::test]
async fn every_source_is_asked_through_the_relay_and_only_on_a_press() {
    let relay = Relay::start(all_answer()).await;
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(peek(dir.path(), IP, NOW), None);
    assert!(relay.seen.lock().unwrap().is_empty(), "чтение известного не спрашивает никого");

    let report = run(dir.path(), &relay, NOW).await;
    let network = Network { kind: Some(airoute_contract::NetKind::Business), provider: "DFRI".into(), tor: true, ..Network::default() };
    assert_eq!(finding(&report, RepSource::Proxycheck), Finding::Network(network));
    assert_eq!(finding(&report, RepSource::StopForumSpam), Finding::Clear);
    assert_eq!(finding(&report, RepSource::DroneBl), Finding::Listed(8));
    assert_eq!(finding(&report, RepSource::SpamCop), Finding::Clear);
    assert_eq!(finding(&report, RepSource::Drop), Finding::Dropped("171.25.0.0/16".into()));
    assert_eq!(report.source(RepSource::Drop).unwrap().list_date, Some(1_798_160_204_000));
    assert_eq!((report.answered(), report.warnings()), (5, 2));
    // сервисы ИИ здесь недоступны: это строки «не достучаться», не отказы
    assert_eq!(report.ai.as_ref().unwrap().items.len(), 4);

    assert_eq!(relay.took("tag=0 "), 1, "без ключа параметр key не передаётся");
    assert_eq!(relay.took("forum.test/api?ip=171.25.193.25&json"), 1);
    assert_eq!(relay.took("dns.test/resolve"), 6, "два пробных и сам адрес на каждый список");
    assert_eq!(relay.took("drop.test"), 1);
    for host in ["api.anthropic.com", "claude.ai", "api.openai.com", "cloudcode-pa.googleapis.com"] {
        assert_eq!(relay.took(&format!("CONNECT {host}:443")), 1, "{host}");
    }
    assert!(relay.seen.lock().unwrap().is_empty());
    assert_eq!(peek(dir.path(), IP, NOW), Some(report));
}

#[tokio::test]
async fn the_real_sources_are_reached_only_by_tunnels_and_silence_is_not_clean() {
    let relay = Relay::start(vec![]).await;
    let dir = tempfile::tempdir().unwrap();
    let report = check(dir.path(), &Services::default(), &relay.client(), &Subject { ip: IP, country: "SE", key: "" }, NOW, || true).await.unwrap();
    assert_eq!((report.answered(), report.warnings(), report.sources.len()), (0, 0, 5));
    assert!(report.sources.iter().all(|s| s.finding == Finding::NoData(Gap::Unreachable)), "{:?}", report.sources);
    let mut hosts: Vec<String> = relay.seen.lock().unwrap().iter().map(|line| line.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect();
    hosts.sort();
    hosts.dedup();
    let asked = ["api.anthropic.com", "api.openai.com", "api.stopforumspam.org", "claude.ai", "cloudcode-pa.googleapis.com", "dns.google", "proxycheck.io", "www.spamhaus.org"];
    assert_eq!(hosts, asked.map(|h| format!("CONNECT {h}:443")));
}

#[tokio::test]
async fn a_repeat_asks_again_only_after_five_minutes_and_keeps_the_self_test_for_a_day() {
    let relay = Relay::start(all_answer()).await;
    let dir = tempfile::tempdir().unwrap();
    let first = run(dir.path(), &relay, NOW).await;
    relay.seen.lock().unwrap().clear();
    assert_eq!(first.again_at, NOW + 5 * MINUTE);
    assert_eq!(run(dir.path(), &relay, NOW + 5 * MINUTE - 1).await, first);
    assert!(relay.seen.lock().unwrap().is_empty());

    let second = run(dir.path(), &relay, NOW + 5 * MINUTE).await;
    assert_eq!(second.source(RepSource::DroneBl).unwrap().at, NOW + 5 * MINUTE);
    assert_eq!(relay.took("dns.test/resolve"), 2, "пробные адреса спрашиваются раз в сутки");
    assert_eq!(relay.took("drop.test"), 0, "список скачивается раз в сутки");
    assert_eq!(relay.took("proxycheck.test"), 1);

    run(dir.path(), &relay, NOW + DAY).await;
    assert_eq!(relay.took("dns.test/resolve"), 6);
    assert_eq!(relay.took("drop.test"), 1);
}

#[tokio::test]
async fn a_key_is_sent_and_a_limit_is_not_asked_again_until_the_next_day() {
    let exhausted = r#"{"status":"denied","message":"1,000 queries exhausted"}"#;
    let relay = Relay::start(vec![("proxycheck.test", 429, exhausted.into())]).await;
    let dir = tempfile::tempdir().unwrap();
    let subject = Subject { ip: IP, country: "SE", key: "11-22-33" };
    let (at, cl) = (services(), relay.client());
    let asked = |now| check(dir.path(), &at, &cl, &subject, now, || true);
    let report = asked(NOW).await.unwrap();
    assert_eq!(finding(&report, RepSource::Proxycheck), Finding::NoData(Gap::Limit));
    assert_eq!(relay.took("&tag=0&key=11-22-33 "), 1);
    asked(NOW + 10 * MINUTE).await.unwrap();
    assert_eq!(relay.took("proxycheck.test"), 0);
    // другой ключ — другой лимит
    forget_refusals(dir.path());
    asked(NOW + 11 * MINUTE).await.unwrap();
    assert_eq!(relay.took("proxycheck.test"), 1);
}

#[tokio::test]
async fn a_list_that_fails_its_self_test_is_not_told_the_address() {
    for (listed, absent) in [(DNS_ABSENT.to_string(), DNS_ABSENT.to_string()), (dns_listed(2), dns_listed(2))] {
        let relay = Relay::start(vec![("name=2.0.0.127.", 200, listed), ("name=1.0.0.127.", 200, absent), ("dns.test", 200, DNS_ABSENT.into())]).await;
        let dir = tempfile::tempdir().unwrap();
        let report = run(dir.path(), &relay, NOW).await;
        for source in [RepSource::DroneBl, RepSource::SpamCop] {
            assert_eq!(finding(&report, source), Finding::NoData(Gap::SelfTest), "{source:?}");
        }
        assert_eq!(relay.took("name=25.193.25.171."), 0);
    }
}

#[tokio::test]
async fn an_old_drop_list_serves_for_a_week() {
    let dir = tempfile::tempdir().unwrap();
    let got = |report: Report| -> SourceReport { report.source(RepSource::Drop).cloned().unwrap() };
    let good = Relay::start(all_answer()).await;
    run(dir.path(), &good, NOW).await;
    // новый список приходит обрезанным
    let cut = Relay::start(vec![("drop.test", 200, "{\"cidr\":\"1.0.0.0/8\"}\n".into())]).await;
    let kept = got(run(dir.path(), &cut, NOW + 6 * DAY).await);
    assert_eq!(kept.finding, Finding::Dropped("171.25.0.0/16".into()));
    assert_eq!(got(run(dir.path(), &cut, NOW + 7 * DAY).await).finding, Finding::NoData(Gap::Format));
}

#[tokio::test]
async fn nothing_is_kept_when_the_proxy_changed_meanwhile_and_a_home_address_is_not_sent() {
    let relay = Relay::start(all_answer()).await;
    let dir = tempfile::tempdir().unwrap();
    let subject = Subject { ip: IP, country: "SE", key: "" };
    let changed = check(dir.path(), &services(), &relay.client(), &subject, NOW, || false).await;
    assert!(changed.unwrap_err().contains("прокси сменился"));
    assert_eq!(peek(dir.path(), IP, NOW), None);
    relay.seen.lock().unwrap().clear();
    let private = Subject { ip: "192.168.1.5", ..subject };
    assert!(check(dir.path(), &services(), &relay.client(), &private, NOW, || true).await.is_err());
    assert!(relay.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_slow_source_and_a_huge_answer_are_no_data() {
    let relay = Relay::start(vec![("huge", 200, "x".repeat(2048))]).await;
    assert_eq!(get(&relay.client(), "http://huge.test/", 1024).await, Err(Gap::Format));
    let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = client_via_relay(ln.local_addr().unwrap().port(), Duration::from_millis(200));
    assert_eq!(get(&silent, "http://slow.test/", 1024).await, Err(Gap::Timeout));
}

#[test]
fn a_key_is_only_letters_digits_and_dashes() {
    assert_eq!(clean_key(" 111111-222222-333333-444444 "), Ok("111111-222222-333333-444444".into()));
    assert_eq!(clean_key(""), Ok(String::new()));
    for bad in ["a&ip=1.1.1.1", "ключключ", "a b c d e", "1234567", &"1".repeat(65)] {
        assert!(clean_key(bad).is_err(), "{bad}");
    }
}
