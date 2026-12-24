//! Claude Code и Codex CLI: что про них сказать и можно ли сейчас ставить. Без DOM: проверяется тестами.
//! Названия инструментов — в договоре (`Tool::name`).

use crate::kit::verdict::{Tone, Verdict};
use airoute_contract::{AppId, LinkPhase, Stage, Tool, ToolView};

pub fn stage_text(stage: Stage) -> &'static str {
    match stage {
        Stage::Prepare => "Готовим установку",
        Stage::Download => "Скачиваем",
        Stage::Install => "Устанавливаем",
        Stage::Connect => "Подключаем к прокси",
    }
}

/// Почему сейчас ставить нельзя; None — можно. Загрузка идёт только через проверенную связь.
pub fn install_block(on: bool, phase: LinkPhase) -> Option<&'static str> {
    if !on || phase == LinkPhase::Off {
        return Some("Чтобы установить, включите AIRoute: загрузка идёт через прокси.");
    }
    match phase {
        LinkPhase::Online => None,
        LinkPhase::Starting | LinkPhase::Checking => Some("Установить можно, когда проверим связь с прокси."),
        _ => Some("Чтобы установить, дождитесь связи с прокси."),
    }
}

/// Что сейчас с инструментом, который уже установлен.
pub fn tool_verdict(tool: ToolView, on: bool, chosen: bool, program: &str) -> Verdict {
    if tool.connected && tool.running {
        return Verdict::new(Tone::Warn, "Открыт сейчас", "Закройте его и откройте заново, чтобы он пошёл через прокси.");
    }
    if tool.connected {
        return Verdict::new(Tone::Good, "Подключён", "Идёт через прокси.");
    }
    if !on {
        return Verdict::new(Tone::Idle, "Установлен", "Подключится, когда включите AIRoute.");
    }
    if !chosen {
        return Verdict::new(Tone::Idle, "Установлен", format!("Подключится, когда включите переключатель «{program}»."));
    }
    Verdict::new(Tone::Warn, "Не подключён", format!("Выключите и снова включите переключатель «{program}»."))
}

/// Инструмент для терминала, который идёт вместе с программой.
pub fn tool_of(app: AppId) -> Option<Tool> {
    match app {
        AppId::Claude => Some(Tool::ClaudeCode),
        AppId::ChatGpt => Some(Tool::CodexCli),
        AppId::Antigravity | AppId::Cursor => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_is_installed_only_over_a_checked_link() {
        assert_eq!(install_block(true, LinkPhase::Online), None);
        use LinkPhase::{Blocked, Checking, Offline, Reconnecting, Starting};
        for phase in [Starting, Checking, Reconnecting, Offline, Blocked] {
            assert!(install_block(true, phase).is_some(), "{phase:?}");
        }
        assert!(install_block(false, LinkPhase::Off).is_some_and(|why| why.contains("включите AIRoute")));
    }

    #[test]
    fn an_installed_tool_asks_for_a_restart_or_explains_why_it_is_not_connected() {
        let tool = ToolView { installed: true, connected: true, running: false };
        let why = |v: Verdict| v.why.unwrap_or_default();
        assert_eq!(tool_verdict(tool, true, true, "Claude").word, "Подключён");
        assert!(why(tool_verdict(ToolView { running: true, ..tool }, true, true, "Claude")).contains("откройте заново"));
        let apart = ToolView { connected: false, ..tool };
        assert!(why(tool_verdict(apart, false, true, "Claude")).contains("включите AIRoute"));
        assert!(why(tool_verdict(apart, true, false, "Claude")).contains("«Claude»"));
    }
}
