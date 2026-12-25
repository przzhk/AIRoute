//! События программы. Имя события — рядом с типом.

use crate::Installable;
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

/// Шаг установки программы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Prepare,
    Download,
    /// Очередь: установщики идут по одному.
    Wait,
    Install,
    Connect,
}

/// "install": ход установки.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub target: Installable,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{roundtrip, AppId};
    use serde_json::json;

    #[test]
    fn link_event() {
        roundtrip(LinkEvent { ts: 5, kind: EventKind::Lost, text: "нет ответа".into() }, json!({"ts": 5, "kind": "lost", "text": "нет ответа"}));
        use EventKind::*;
        roundtrip(
            [Lost, Back, Blocked, Frozen, Thawed, Switched, Returned, Network, Wake],
            json!(["lost", "back", "blocked", "frozen", "thawed", "switched", "returned", "network", "wake"]),
        );
    }

    #[test]
    fn install_progress() {
        let event = InstallProgress { target: AppId::ChatGpt.into(), stage: Stage::Download, percent: Some(7) };
        roundtrip(event, json!({"target": "chatgpt", "stage": "download", "percent": 7}));
        roundtrip([Stage::Prepare, Stage::Download, Stage::Wait, Stage::Install, Stage::Connect], json!(["prepare", "download", "wait", "install", "connect"]));
    }

    #[test]
    fn update_events() {
        roundtrip(Release { version: "3.0.0".into(), notes: None }, json!({"version": "3.0.0", "notes": null}));
        roundtrip(UpdateProgress { percent: None }, json!({"percent": null}));
        roundtrip(UpdateProgress { percent: Some(100) }, json!({"percent": 100}));
    }
}
