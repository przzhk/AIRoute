//! События программы. Имя события — рядом с типом.

use crate::Tool;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Lost,
    Back,
    Blocked,
    Frozen,
    Thawed,
    Switched,
    Returned,
    Network,
    Wake,
}

/// "link_event": строка журнала защиты.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinkEvent {
    pub ts: i64,
    pub kind: EventKind,
    pub text: String,
}

/// Шаг установки инструмента для терминала.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Prepare,
    Download,
    Install,
    Connect,
}

/// "install": ход установки инструмента.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub tool: Tool,
    pub stage: Stage,
    pub percent: Option<u8>,
}

/// "update": найденное обновление; им же отвечает кнопка «Проверить».
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub notes: Option<String>,
}

/// "update_progress": сколько процентов установщика скачано.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct UpdateProgress {
    /// None — сервер не сказал размер файла.
    pub percent: Option<u8>,
}
