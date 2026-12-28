//! docs/mac/sample-events.jsonl: wire lines for the Swift decoding tests, produced by the real types.
//! After a change of shapes: `UPDATE_FIXTURES=1 cargo test -p airoute-backend --test fixtures`.

use airoute_backend::demo::DemoBackend;
use airoute_backend::protocol::{decode, value, Backend, Outbox};
use airoute_contract::*;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};

const PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/mac/sample-events.jsonl");
const NOW: i64 = 1_798_450_000_000;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn event(name: &str, data: impl serde::Serialize) -> Value {
    json!({ "type": "event", "event": name, "data": data })
}

fn ok(id: u64, result: impl serde::Serialize) -> Value {
    json!({ "type": "response", "id": id, "ok": true, "result": value(result).unwrap() })
}

async fn transcript() -> String {
    let (out, _writer) = Outbox::new(Sink::default());
    let demo = DemoBackend::new(out, || NOW, 0);
    let mut lines = vec![event("hello", json!({ "protocol": 1, "version": "2.8.0", "demo": true, "pid": 4242 }))];
    let mut id = 0;
    let mut state = Value::Null;
    let login = |user: &str| json!({ "host": "203.0.113.10", "port": 22, "user": user, "auth": { "password": "example" } });
    let none = json!({});
    let calls = [
        ("get_state", none.clone()),
        ("parse_proxy_cmd", json!({ "raw": "socks5://user:pass@host.example:1080" })),
        ("set_active", json!({ "id": "p2" })),
        ("set_active", json!({ "id": "nobody" })),
        ("ping_proxy", json!({ "id": "p1" })),
        ("route_of", json!({ "address": "claude.ai" })),
        ("route_of", json!({ "address": "example.org" })),
        ("run_checks", none.clone()),
        ("run_speed", none.clone()),
        ("get_stats", none.clone()),
        ("get_latency", none.clone()),
        ("get_events", none.clone()),
        ("set_reputation_key", json!({ "key": "abcd-1234-efgh" })),
        ("get_app_icons", json!({ "refresh": false })),
        ("get_installed_apps", none.clone()),
        ("app_offers", none.clone()),
        ("server_connect", json!({ "login": login("root") })),
        ("server_connect", json!({ "login": login("expired") })),
        ("export_settings", json!({ "path": "/tmp/airoute.json", "withPasswords": false })),
        ("open_log", none.clone()),
    ];
    for (method, params) in calls {
        id += 1;
        let request = json!({ "type": "request", "id": id, "method": method, "params": params });
        let (_, call) = decode(&request.to_string()).unwrap();
        lines.push(request);
        match demo.clone().call(call).await {
            Ok(result) => {
                if method == "get_state" {
                    state = result.clone();
                }
                lines.push(ok(id, result));
            }
            Err(message) => lines.push(json!({ "type": "response", "id": id, "ok": false, "error": { "code": "failed", "message": message } })),
        }
    }

    // shapes the demo calls above do not reach
    let applied: Applied = serde_json::from_value(json!({ "state": state, "msgs": ["Прокси удалён."], "errors": ["пример ошибки"] })).unwrap();
    for reply in [
        ServerReply::NewPassword,
        ServerReply::KeyLocked,
        ServerReply::KeyChanged { fingerprint: "SHA256:example".into() },
        ServerReply::Removed(Box::new(applied.clone())),
    ] {
        id += 1;
        lines.push(ok(id, reply));
    }
    for done in [ServerDone::Works(Box::new(applied.clone())), ServerDone::PortClosed { port: 443 }, ServerDone::Slowed] {
        id += 1;
        lines.push(ok(id, done));
    }
    let gaps = [Gap::Timeout, Gap::Unreachable, Gap::Http(429), Gap::Limit, Gap::Refused("example".into()), Gap::SelfTest, Gap::Format];
    let mut findings: Vec<Finding> = gaps.into_iter().map(Finding::NoData).collect();
    findings.extend([Finding::Dropped("SBL1".into()), Finding::Clear, Finding::Listed(1)]);
    let sources = findings
        .into_iter()
        .map(|finding| SourceReport { source: RepSource::Drop, at: NOW, asked: NOW, finding, retry: None, list_date: Some(NOW) })
        .collect();
    id += 1;
    lines.push(ok(id, Reputation { report: Some(Report { ip: "203.0.113.7".into(), sources, ai: None, again_at: NOW }), key_tail: String::new() }));
    id += 1;
    lines.push(ok(id, Reputation::default()));
    id += 1;
    lines.push(ok(id, value(applied).unwrap()));
    id += 1;
    lines.push(ok(id, ()));
    for (code, rejected) in [("parse", None), ("unknown_method", Some(90)), ("bad_params", Some(91)), ("internal", Some(92))] {
        lines.push(json!({ "type": "response", "id": rejected, "ok": false, "error": { "code": code, "message": "example" } }));
    }

    lines.push(event("state", &state));
    let mut stopped = state.clone();
    stopped["on"] = json!(false);
    stopped["onSince"] = json!(0);
    stopped["revision"] = json!(99);
    stopped["link"] = value(LinkView { phase: LinkPhase::Reconnecting, since: NOW, reason: "Прокси не отвечает".into(), next_try_at: Some(NOW + 2000), on_backup: true }).unwrap();
    stopped["guard"]["frozen"] = value(vec![FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 6 }]).unwrap();
    stopped["relayError"] = json!("релей на порту 18765 не ответил");
    let _: State = serde_json::from_value(stopped.clone()).unwrap();
    lines.push(event("state", stopped));
    lines.push(event("stats", Stats::default()));
    lines.push(event("latency", (NOW, Some(84u64)) as LatencyPoint));
    lines.push(event("latency", (NOW + 5000, None) as LatencyPoint));
    use EventKind::*;
    for kind in [Lost, Back, Blocked, Frozen, Thawed, Switched, Returned, Network, Wake] {
        lines.push(event("link_event", LinkEvent { ts: NOW, kind, text: "пример".into() }));
    }
    for (stage, percent) in [(Stage::Prepare, None), (Stage::Download, Some(40)), (Stage::Wait, None), (Stage::Install, None), (Stage::Connect, None)] {
        lines.push(event("install", InstallProgress { target: Tool::ClaudeCode.into(), stage, percent }));
    }
    lines.push(event("install", InstallProgress { target: AppId::ChatGpt.into(), stage: Stage::Download, percent: Some(5) }));
    use ServerStep::*;
    for step in [Connect, Inspect, Download, Install, Check, Remove] {
        lines.push(event("server", ServerProgress { step, percent: (step == Download).then_some(50) }));
    }
    lines.push(event("notify", json!({ "title": "AIRoute: прокси не отвечает", "body": "Claude заморожен до восстановления связи." })));
    lines.push(event("fatal", json!({ "code": "already_running", "message": "AIRoute уже запущена." })));
    lines.iter().map(|l| format!("{l}\n")).collect()
}

#[tokio::test]
async fn the_sample_file_is_current() {
    // the hint of one group names the system (core/src/hosts.rs): the sample is the Mac one everywhere
    let as_mac = |text: String| text.replace("Claude для Windows", "Claude для Mac").replace('\r', "");
    let now = as_mac(transcript().await);
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(PATH, &now).unwrap();
    }
    let saved = as_mac(std::fs::read_to_string(PATH).unwrap_or_default());
    assert!(saved == now, "docs/mac/sample-events.jsonl is out of date: run with UPDATE_FIXTURES=1");
}
