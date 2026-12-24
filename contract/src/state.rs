//! Состояние программы: им живёт всё окно.

use crate::OptionName;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    pub failover: bool,
    pub relay_port: u16,
    pub relay_error: String,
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
    pub country: String,
    pub ip: String,
    pub version: String,
    pub link: LinkView,
    pub guard: GuardView,
    pub tools: ToolsView,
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
