//! Ответы команд.

use crate::{Release, State};
use serde::{Deserialize, Serialize};

/// Ответ команды, которая меняет настройки: новое состояние и что сказать человеку.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    pub state: State,
    pub msgs: Vec<String>,
    /// Что не получилось сделать в системе. Отдельно от msgs: окно не угадывает вид сообщения по словам.
    #[serde(default)]
    pub errors: Vec<String>,
}

/// Адрес прокси, каким его поняла программа.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParsedProxy {
    pub display: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
    /// Отсюда не проверить: это и не «хорошо», и не «плохо».
    Unknown,
}

/// Строка проверки прокси.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckItem {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub text: String,
    pub ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HostStat {
    pub host: String,
    pub up: u64,
    pub down: u64,
    pub conns: u64,
    pub errors: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnLog {
    pub ts: i64,
    pub host: String,
    pub via: String,
    pub up: u64,
    pub down: u64,
    pub ms: u64,
    pub error: Option<String>,
}

/// Трафик: ответ get_stats и событие "stats".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub active: u64,
    pub total_up: u64,
    pub total_down: u64,
    pub hosts: Vec<HostStat>,
    pub log: Vec<ConnLog>,
}

/// Время замера (мс с 1970) и задержка; None, если связи не было. Ответ get_latency — список, событие "latency" — один.
pub type LatencyPoint = (i64, Option<u64>);

/// Как программа поступит с адресом.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Proxy,
    Blocked,
    Direct,
}

/// Куда пойдёт адрес, который набрал человек.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteOf {
    pub host: String,
    pub route: Decision,
    /// Набор, из-за которого так решено.
    pub group: Option<String>,
}

/// Ответ на «Проверить обновления»: version и notes есть, только когда обновление есть.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub available: bool,
    #[serde(flatten)]
    pub release: Option<Release>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roundtrip;
    use crate::state::tests::{sample_state, sample_state_json};
    use serde_json::json;

    #[test]
    fn answer_to_a_change_is_state_and_messages() {
        roundtrip(
            Applied { state: sample_state(), msgs: vec!["Прокси удалён.".into()], errors: vec!["Claude Code: отказ".into()] },
            json!({"state": sample_state_json(), "msgs": ["Прокси удалён."], "errors": ["Claude Code: отказ"]}),
        );
        // прежний ответ без errors и состояние без restart читаются
        let mut old = sample_state_json();
        old.as_object_mut().unwrap().remove("restart");
        let read: Applied = serde_json::from_value(json!({"state": old, "msgs": []})).unwrap();
        assert!(read.errors.is_empty() && read.state.restart.is_empty());
    }

    #[test]
    fn parsed_proxy_and_check_item() {
        roundtrip(ParsedProxy { display: "http://1.2.3.4:80".into() }, json!({"display": "http://1.2.3.4:80"}));
        let item = CheckItem { id: "conn".into(), name: "Связь".into(), status: Status::Ok, text: "да".into(), ms: None };
        roundtrip(item, json!({"id": "conn", "name": "Связь", "status": "ok", "text": "да", "ms": null}));
        roundtrip([Status::Ok, Status::Warn, Status::Fail, Status::Unknown], json!(["ok", "warn", "fail", "unknown"]));
    }

    #[test]
    fn traffic() {
        let stats = Stats {
            active: 1,
            total_up: 2,
            total_down: 3,
            hosts: vec![HostStat { host: "example.com".into(), up: 2, down: 3, conns: 1, errors: 0 }],
            log: vec![ConnLog { ts: 5, host: "a.example.com:443".into(), via: "P".into(), up: 2, down: 3, ms: 4, error: None }],
        };
        roundtrip(stats, json!({"active": 1, "total_up": 2, "total_down": 3,
            "hosts": [{"host": "example.com", "up": 2, "down": 3, "conns": 1, "errors": 0}],
            "log": [{"ts": 5, "host": "a.example.com:443", "via": "P", "up": 2, "down": 3, "ms": 4, "error": null}]}));
    }

    #[test]
    fn route_of_an_address() {
        let answer = RouteOf { host: "claude.ai".into(), route: Decision::Proxy, group: Some("claude".into()) };
        roundtrip(answer, json!({"host": "claude.ai", "route": "proxy", "group": "claude"}));
        roundtrip([Decision::Proxy, Decision::Blocked, Decision::Direct], json!(["proxy", "blocked", "direct"]));
    }

    /// Поля обновления лежат рядом с `available`: без обновления их нет совсем.
    #[test]
    fn update_answer_has_version_only_when_available() {
        roundtrip(UpdateInfo { available: false, release: None }, json!({"available": false}));
        for notes in [Some("что нового".to_string()), None] {
            let release = Release { version: "3.0.0".into(), notes: notes.clone() };
            roundtrip(UpdateInfo { available: true, release: Some(release) }, json!({"available": true, "version": "3.0.0", "notes": notes}));
        }
    }
}
