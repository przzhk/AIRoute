//! Репутация адреса для браузера. rep=clean|warn|partial|failed — уже проверено с таким итогом, без параметра
//! проверки ещё не было и кнопка найдёт предупреждения. key=1 — ключ сохранён, long=1 — длинные названия.

use super::{now, param, state};
use airoute_contract::{
    AiReport, CheckItem, Finding, Gap, NetKind, Network, RepSource, Report, Reputation, SourceReport, Status,
};
use std::cell::RefCell;

thread_local! {
    static KNOWN: RefCell<Option<Reputation>> = RefCell::default();
}

fn findings(outcome: &str) -> [Finding; 5] {
    let provider = if param("long").is_some() {
        "Example Cloud Hosting and Network Services International Limited Liability Company".into()
    } else {
        "Example Hosting B.V.".into()
    };
    let network = Network {
        kind: Some(NetKind::Hosting),
        provider,
        asn: "AS64500".into(),
        country: "NL".into(),
        hosting: true,
        vpn: outcome != "clean",
        ..Network::default()
    };
    let forum = Finding::Forum { times: 26, last: now() - 6 * 24 * 3_600_000, fresh: true, tor: false };
    let clear = || Finding::Clear;
    match outcome {
        "clean" => [Finding::Network(network), clear(), clear(), clear(), clear()],
        "partial" => [Finding::NoData(Gap::Limit), clear(), Finding::NoData(Gap::Timeout), clear(), clear()],
        "failed" => std::array::from_fn(|_| Finding::NoData(Gap::Unreachable)),
        _ => {
            let network = Network { attacks: vec![("login_attempt".into(), 4)], ..network };
            [Finding::Network(network), forum, Finding::Listed(9), Finding::NoData(Gap::SelfTest), clear()]
        }
    }
}

fn report(outcome: &str) -> Report {
    let ip = state::read().map(|s| s.ip).unwrap_or_default();
    let at = now();
    let sources = RepSource::ALL.into_iter().zip(findings(outcome)).map(|(source, finding)| SourceReport {
        source,
        at,
        asked: at,
        list_date: (source == RepSource::Drop && finding.answered()).then_some(at - 3_600_000),
        finding,
        retry: None,
    });
    let item = |name: &str, status, ms| CheckItem { id: name.into(), name: name.into(), status, text: String::new(), ms };
    let items = if outcome == "failed" {
        ["api.anthropic.com", "claude.ai", "api.openai.com", "Google (Antigravity)"].map(|n| item(n, Status::Fail, None)).to_vec()
    } else {
        vec![
            item("api.anthropic.com", Status::Ok, Some(212)),
            item("claude.ai", Status::Unknown, Some(188)),
            item("api.openai.com", Status::Ok, Some(240)),
            item("Google (Antigravity)", Status::Ok, Some(197)),
        ]
    };
    Report { ip, sources: sources.collect(), ai: Some(AiReport { at, items }), again_at: at + 5 * 60_000 }
}

fn keep(change: impl FnOnce(&mut Reputation)) -> Reputation {
    KNOWN.with_borrow_mut(|known| {
        let known = known.get_or_insert_with(|| Reputation {
            report: param("rep").filter(|r| r != "none").map(|outcome| report(&outcome)),
            key_tail: if param("key").is_some() { "4a7f".into() } else { String::new() },
        });
        change(known);
        known.clone()
    })
}

pub fn get() -> Reputation {
    keep(|_| {})
}

pub fn check() -> Reputation {
    let found = report(&param("rep").filter(|r| r != "none").unwrap_or_else(|| "warn".into()));
    keep(|known| known.report = Some(found))
}

pub fn set_key(key: &str) -> Reputation {
    let key = key.trim();
    let tail = key.chars().skip(key.chars().count().saturating_sub(4)).collect();
    keep(|known| known.key_tail = tail)
}
