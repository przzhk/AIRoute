//! Ответы команд.

use crate::{Release, State};
use serde::{Deserialize, Serialize};

/// Ответ команды, которая меняет настройки: новое состояние и что сказать человеку.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    pub state: State,
    pub msgs: Vec<String>,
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
