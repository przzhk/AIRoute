//! Настройка своего сервера: окно отдаёт вход, программа ставит на сервер прокси и добавляет его к остальным.

use crate::Applied;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Вход на сервер. Живёт только в памяти, на диск и в журнал не попадает.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerLogin {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: ServerAuth,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerAuth {
    Password(String),
    Key { path: String, passphrase: String },
}

/// Секрет не должен попасть в журнал вместе со всем входом.
impl fmt::Debug for ServerAuth {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            ServerAuth::Password(_) => "пароль",
            ServerAuth::Key { .. } => "ключ",
        })
    }
}

/// Чем кончился вход. Всё, кроме `Ready`, просит человека о чём-то и продолжается с того же места.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ServerReply {
    /// Сервер осмотрен и пока не изменён.
    Ready(ServerPlan),
    /// Хостинг требует сменить пароль при первом входе.
    NewPassword,
    /// Файл ключа защищён паролем.
    KeyLocked,
    /// Отпечаток не тот, что запомнен в прошлый раз.
    KeyChanged { fingerprint: String },
    /// Только для `server_remove`: с сервера убрано, прокси из списка тоже.
    Removed(Box<Applied>),
}

/// Что будет сделано на сервере.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerPlan {
    pub fingerprint: String,
    /// «Debian 12».
    pub system: String,
    /// Код страны, в которой сервер выходит в интернет; пусто — узнать не удалось.
    pub country: String,
    pub port: u16,
    /// Прокси AIRoute на сервере уже стоит: его ключи и порт сохранятся.
    pub installed: bool,
    /// Что стоит знать до установки, готовыми фразами.
    pub notes: Vec<String>,
}

/// Ошибка команды, которую прервали кнопкой: окно отличает её от неудачи.
pub const SERVER_CANCELLED: &str = "Отменено.";
/// Ошибка команды, которой нужен вход, а его уже нет: окно возвращает на экран входа.
pub const SERVER_CLOSED: &str = "Связь с сервером закрылась: программа не держит вход дольше 10 минут и после закрытия окна. \
    Войдите ещё раз, начатое сохранилось.";

/// Событие "server".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerProgress {
    pub step: ServerStep,
    /// Есть только там, где известно, сколько передать: архив прокси.
    pub percent: Option<u8>,
}

/// "server": ход настройки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerStep {
    Connect,
    Inspect,
    Download,
    Install,
    Check,
    Remove,
}

/// Чем кончилась установка. Прокси добавлен, только когда через него прошли данные.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ServerDone {
    Works(Box<Applied>),
    /// Прокси стоит, но снаружи порт закрыт: его открывают в панели хостинга.
    PortClosed { port: u16 },
    /// Связь обрывается после первых килобайт: провайдер замедляет этот хостинг.
    Slowed,
}

/// Сервер, который настроила программа.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerView {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Какие прокси из списка на нём работают.
    pub proxies: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roundtrip;
    use serde_json::json;

    #[test]
    fn login_keeps_its_secret_out_of_debug() {
        let login = |auth| ServerLogin { host: "203.0.113.5".into(), port: 22, user: "root".into(), auth };
        let password = login(ServerAuth::Password("s3cret".into()));
        let key = login(ServerAuth::Key { path: "C:\\k".into(), passphrase: "s3cret".into() });
        assert!(!format!("{password:?} {key:?}").contains("s3cret"));
        roundtrip(password, json!({"host": "203.0.113.5", "port": 22, "user": "root", "auth": {"password": "s3cret"}}));
        roundtrip(key, json!({"host": "203.0.113.5", "port": 22, "user": "root", "auth": {"key": {"path": "C:\\k", "passphrase": "s3cret"}}}));
    }

    #[test]
    fn replies() {
        let plan = ServerPlan { fingerprint: "SHA256:x".into(), system: "Debian 12".into(), country: "DE".into(), port: 443, installed: false, notes: vec![] };
        let ready = json!({"kind": "ready", "fingerprint": "SHA256:x", "system": "Debian 12", "country": "DE", "port": 443, "installed": false, "notes": []});
        roundtrip(ServerReply::Ready(plan), ready);
        roundtrip([ServerReply::NewPassword, ServerReply::KeyLocked], json!([{"kind": "newPassword"}, {"kind": "keyLocked"}]));
        roundtrip(ServerReply::KeyChanged { fingerprint: "SHA256:y".into() }, json!({"kind": "keyChanged", "fingerprint": "SHA256:y"}));
        roundtrip([ServerDone::PortClosed { port: 443 }, ServerDone::Slowed], json!([{"kind": "portClosed", "port": 443}, {"kind": "slowed"}]));
        use ServerStep::*;
        roundtrip([Connect, Inspect, Download, Install, Check, Remove], json!(["connect", "inspect", "download", "install", "check", "remove"]));
        roundtrip(ServerProgress { step: Download, percent: Some(40) }, json!({"step": "download", "percent": 40}));
    }
}
