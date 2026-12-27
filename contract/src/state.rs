//! Состояние программы: им живёт всё окно.

use crate::{OptionName, ServerView};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::str::FromStr;

/// Реже раза в сутки связь не проверяется.
pub const MAX_CHECK_MIN: u32 = 1440;

/// Всё состояние окна: ответ get_state и событие "state".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Растёт с каждой отправкой: по нему окно отбрасывает опоздавшее.
    pub revision: u64,
    pub proxies: Vec<ProxyView>,
    pub active: Option<String>,
    /// Прокси, который выбрал человек, пока вместо него работает запасной.
    pub home: Option<String>,
    pub failover: bool,
    pub relay_port: u16,
    pub relay_error: String,
    /// Что не подключилось или не вернулось при последнем применении настроек.
    pub apply_errors: Vec<String>,
    pub on: bool,
    pub on_since: i64,
    pub antigravity: bool,
    pub antigravity_installed: bool,
    pub env_vars: bool,
    pub autostart: bool,
    /// 0 выключает проверку, иначе от 1 до [`MAX_CHECK_MIN`] минут.
    pub auto_check_min: u32,
    pub notify: bool,
    pub theme: Theme,
    pub setup_done: bool,
    pub groups: Vec<Group>,
    pub groups_on: BTreeMap<String, bool>,
    pub presets: Vec<Group>,
    pub presets_on: BTreeMap<String, bool>,
    pub extra_domains: String,
    pub domains: Vec<String>,
    pub apps: Vec<AppView>,
    /// Открытые раньше, чем до них дошли настройки прокси: идут напрямую, пока их не перезапустят.
    pub stale: Vec<AppId>,
    pub country: String,
    pub ip: String,
    pub version: String,
    pub link: LinkView,
    pub guard: GuardView,
    pub tools: ToolsView,
    pub servers: Vec<ServerView>,
    /// Когда в последний раз искали обновления, мс с 1970.
    pub last_update_check: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Как в Windows.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProxyView {
    pub id: String,
    pub name: String,
    pub scheme: String,
    pub display: String,
    pub active: bool,
    pub incomplete: bool,
}

/// Набор адресов: основной (группа) или дополнительный (набор).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub hint: String,
    pub domains: Vec<String>,
}

/// Программа, за которой следит AIRoute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppId {
    Claude,
    ChatGpt,
    Antigravity,
    /// Grok Build, бывший Cursor.
    Cursor,
}

impl AppId {
    /// Имя программы в командах окна, в JSON и в разговоре со сторожем.
    pub fn as_str(self) -> &'static str {
        match self {
            AppId::Claude => "claude",
            AppId::ChatGpt => "chatgpt",
            AppId::Antigravity => "antigravity",
            AppId::Cursor => "cursor",
        }
    }

    /// Настройка, которая отвечает за маршрут программы.
    pub fn route(self) -> OptionName {
        match self {
            AppId::Claude => OptionName::Group("claude".into()),
            AppId::ChatGpt => OptionName::Group("openai".into()),
            AppId::Antigravity => OptionName::Group("antigravity".into()),
            AppId::Cursor => OptionName::Preset("cursor".into()),
        }
    }
}

impl FromStr for AppId {
    type Err = String;

    fn from_str(id: &str) -> Result<Self, String> {
        Ok(match id {
            "claude" => Self::Claude,
            "chatgpt" => Self::ChatGpt,
            "antigravity" => Self::Antigravity,
            "cursor" => Self::Cursor,
            _ => return Err(format!("неизвестная программа {id}")),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppView {
    pub id: AppId,
    pub name: String,
    pub running: bool,
}

/// Что сейчас со связью через прокси.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkPhase {
    /// Выключено или прокси не добавлен.
    #[default]
    Off,
    /// Релей или sing-box запускается, страна ещё не известна.
    Starting,
    Online,
    /// Что-то изменилось (сеть, прокси, выход из сна), идёт проверка.
    Checking,
    /// Прокси не отвечает, следующая попытка назначена.
    Reconnecting,
    /// Сети нет совсем.
    Offline,
    /// Прокси вышел в стране, где сервисы ИИ закрыты.
    Blocked,
}

impl LinkPhase {
    /// То же имя, что в JSON: по нему состояние различают стили.
    pub fn name(self) -> &'static str {
        match self {
            LinkPhase::Off => "off",
            LinkPhase::Starting => "starting",
            LinkPhase::Online => "online",
            LinkPhase::Checking => "checking",
            LinkPhase::Reconnecting => "reconnecting",
            LinkPhase::Offline => "offline",
            LinkPhase::Blocked => "blocked",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub phase: LinkPhase,
    /// С какого момента (мс с 1970).
    pub since: i64,
    /// Обычными словами; пусто, когда всё хорошо.
    pub reason: String,
    /// Когда следующая попытка (мс с 1970).
    pub next_try_at: Option<i64>,
    /// Работает запасной прокси, программа вернётся к выбранному.
    pub on_backup: bool,
}

/// Замороженная программа.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrozenView {
    pub id: AppId,
    pub name: String,
    pub processes: usize,
}

/// Защита от выхода в сеть мимо прокси: настройки и то, что она сейчас держит.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GuardView {
    pub protect: bool,
    pub freeze: bool,
    pub released: bool,
    pub frozen: Vec<FrozenView>,
}

/// Инструмент для терминала: идёт вместе с программой, отдельного переключателя нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    ClaudeCode,
    CodexCli,
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "Claude Code",
            Tool::CodexCli => "Codex CLI",
        }
    }
}

/// Что ставится по кнопке «Установить»: программа для терминала или программа с окном.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Installable {
    Tool(Tool),
    App(AppId),
}

impl From<Tool> for Installable {
    fn from(tool: Tool) -> Self {
        Installable::Tool(tool)
    }
}

impl From<AppId> for Installable {
    fn from(app: AppId) -> Self {
        Installable::App(app)
    }
}

/// Как поставить программу с окном на этом компьютере.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    /// Одной кнопкой, без вопросов Windows.
    Direct,
    /// Одной кнопкой, но Windows спросит разрешение администратора.
    AsksWindows,
    /// Только со страницы загрузки: у этой учётной записи нет прав администратора.
    Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppOffer {
    pub id: AppId,
    /// Сколько скачивать, МБ, округлённо.
    pub size_mb: u32,
    pub way: Way,
    /// Страница загрузки открывает Microsoft Store: он качает сам, не через прокси.
    pub store: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolView {
    pub installed: bool,
    pub connected: bool,
    pub running: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsView {
    pub claude_code: ToolView,
    pub codex_cli: ToolView,
}

impl ToolsView {
    pub fn of(&self, tool: Tool) -> ToolView {
        match tool {
            Tool::ClaudeCode => self.claude_code,
            Tool::CodexCli => self.codex_cli,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::roundtrip;
    use serde_json::{json, Value};

    pub(crate) fn sample_state() -> State {
        State {
            revision: 7,
            proxies: vec![ProxyView { id: "p1".into(), name: "Мой".into(), scheme: "http".into(), display: "http://10.0.0.1:80".into(), active: true, incomplete: false }],
            active: Some("p1".into()),
            home: None,
            failover: true,
            relay_port: 18765,
            relay_error: String::new(),
            apply_errors: vec![],
            on: true,
            on_since: 1000,
            antigravity: false,
            antigravity_installed: true,
            env_vars: false,
            autostart: true,
            auto_check_min: 10,
            notify: true,
            theme: Theme::Dark,
            setup_done: false,
            groups: vec![Group { id: "claude".into(), name: "Claude".into(), hint: "чат".into(), domains: vec!["claude.ai".into()] }],
            groups_on: [("claude".to_string(), true)].into(),
            presets: vec![],
            presets_on: BTreeMap::new(),
            extra_domains: "a.com\nb.org".into(),
            domains: vec!["a.com".into()],
            apps: vec![AppView { id: AppId::ChatGpt, name: "ChatGPT".into(), running: true }],
            country: "DE".into(),
            ip: "1.2.3.4".into(),
            version: "2.5.0".into(),
            link: LinkView { phase: LinkPhase::Reconnecting, since: 5, reason: "нет ответа".into(), next_try_at: Some(9), on_backup: false },
            guard: GuardView { protect: true, freeze: true, released: false, frozen: vec![FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 3 }] },
            tools: ToolsView { claude_code: ToolView { installed: true, connected: true, running: false }, codex_cli: ToolView::default() },
            servers: vec![],
            last_update_check: None,
            stale: vec![],
        }
    }

    pub(crate) fn sample_state_json() -> Value {
        let mut v = json!({
            "revision": 7,
            "proxies": [{"id": "p1", "name": "Мой", "scheme": "http", "display": "http://10.0.0.1:80", "active": true, "incomplete": false}],
            "active": "p1",
            "home": null,
            "failover": true,
            "relayPort": 18765,
            "relayError": "",
            "applyErrors": [],
            "on": true,
            "onSince": 1000,
            "antigravity": false,
            "antigravityInstalled": true,
            "envVars": false,
            "autostart": true,
            "autoCheckMin": 10,
            "notify": true,
            "theme": "dark",
            "setupDone": false,
            "groups": [{"id": "claude", "name": "Claude", "hint": "чат", "domains": ["claude.ai"]}],
            "groupsOn": {"claude": true},
            "presets": [],
            "presetsOn": {},
            "extraDomains": "a.com\nb.org",
            "domains": ["a.com"],
            "apps": [{"id": "chatgpt", "name": "ChatGPT", "running": true}],
            "country": "DE",
            "ip": "1.2.3.4",
            "version": "2.5.0",
            "lastUpdateCheck": null,
            "stale": [],
        });
        // отдельно: одному json! столько ключей не осилить
        v["link"] = json!({"phase": "reconnecting", "since": 5, "reason": "нет ответа", "nextTryAt": 9, "onBackup": false});
        v["guard"] = json!({"protect": true, "freeze": true, "released": false, "frozen": [{"id": "claude", "name": "Claude", "processes": 3}]});
        v["tools"] = json!({"claudeCode": {"installed": true, "connected": true, "running": false},
                "codexCli": {"installed": false, "connected": false, "running": false}});
        v["servers"] = json!([]);
        v
    }

    #[test]
    fn state_json() {
        roundtrip(sample_state(), sample_state_json());
    }

    #[test]
    fn words_of_the_state() {
        roundtrip([Theme::System, Theme::Light, Theme::Dark], json!(["system", "light", "dark"]));
        use LinkPhase::*;
        let phases = [Off, Starting, Online, Checking, Reconnecting, Offline, Blocked];
        roundtrip(phases, json!(["off", "starting", "online", "checking", "reconnecting", "offline", "blocked"]));
        roundtrip(phases, json!(phases.map(LinkPhase::name)));
        roundtrip([Tool::ClaudeCode, Tool::CodexCli], json!(["claudeCode", "codexCli"]));
    }

    #[test]
    fn app_ids_are_spelled_the_same_everywhere() {
        for app in [AppId::Claude, AppId::ChatGpt, AppId::Antigravity, AppId::Cursor] {
            roundtrip(app, json!(app.as_str()));
            assert_eq!(app.as_str().parse(), Ok(app));
        }
        assert!("Claude".parse::<AppId>().is_err());
    }

    #[test]
    fn installable_names_do_not_collide() {
        roundtrip(Installable::Tool(Tool::ClaudeCode), json!("claudeCode"));
        roundtrip(Installable::App(AppId::Claude), json!("claude"));
        let offer = AppOffer { id: AppId::ChatGpt, size_mb: 860, way: Way::AsksWindows, store: true };
        roundtrip(offer, json!({"id": "chatgpt", "sizeMb": 860, "way": "asksWindows", "store": true}));
    }

    #[test]
    fn every_app_has_its_route() {
        let routes = [AppId::Claude, AppId::ChatGpt, AppId::Antigravity, AppId::Cursor].map(|app| app.route().to_string());
        assert_eq!(routes, ["group:claude", "group:openai", "group:antigravity", "preset:cursor"]);
    }
}
