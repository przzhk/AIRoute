//! Установка по кнопке и Claude Code с Codex CLI: что про них сказать и можно ли сейчас ставить. Без DOM:
//! проверяется тестами.

use crate::kit::verdict::{Tone, Verdict};
use airoute_contract::{AppId, AppOffer, Installable, LinkPhase, Stage, State, Tool, ToolView, Way};

pub fn stage_text(stage: Stage, way: Option<Way>) -> &'static str {
    match stage {
        Stage::Prepare => "Готовлю установку",
        Stage::Download => "Скачиваю",
        Stage::Wait => "Жду, пока закончится другая установка",
        Stage::Install if way == Some(Way::AsksWindows) => "Устанавливаю. Если Windows спросит разрешение, нажмите «Да»",
        Stage::Install => "Устанавливаю",
        Stage::Connect => "Подключаю к прокси",
    }
}

/// Название того, что ставится.
pub fn install_name(target: Installable, state: &State) -> String {
    match target {
        Installable::Tool(tool) => tool.name().into(),
        Installable::App(app) => state.apps.iter().find(|a| a.id == app).map(|a| a.name.clone()).unwrap_or_default(),
    }
}

/// Можно ли ещё отменить. Начавшийся установщик программы с окном не прерывают: она осталась бы поставленной наполовину.
/// Подключение идёт уже после установки, отменять там нечего.
pub fn cancellable(target: Installable, stage: Stage) -> bool {
    match stage {
        Stage::Prepare | Stage::Download | Stage::Wait => true,
        Stage::Install => matches!(target, Installable::Tool(_)),
        Stage::Connect => false,
    }
}

/// Надпись кнопки, пока установка не начата. `offer` есть только у программ с окнами.
pub fn install_label(offer: Option<AppOffer>) -> String {
    match offer {
        Some(AppOffer { way: Way::Page, .. }) => "Открыть страницу загрузки".into(),
        Some(offer) => format!("Установить ({} МБ)", offer.size_mb),
        None => "Установить".into(),
    }
}

/// Что будет по нажатию на кнопку.
pub fn offer_text(offer: Option<AppOffer>) -> &'static str {
    match offer.map(|o| (o.way, o.store)) {
        None => "Скачаю и сразу подключу к прокси",
        Some((Way::Direct, _)) => "",
        Some((Way::AsksWindows, _)) => "Windows спросит разрешение",
        Some((Way::Page, false)) => "Одной кнопкой не поставить: у этой учётной записи нет прав администратора",
        Some((Way::Page, true)) => "Одной кнопкой не поставить: нет прав администратора. Microsoft Store скачивает сам, не через прокси",
    }
}

/// Почему сейчас ставить нельзя; None — можно. Загрузка идёт только через проверенную связь.
pub fn install_block(on: bool, phase: LinkPhase) -> Option<&'static str> {
    if !on || phase == LinkPhase::Off {
        return Some("Чтобы установить, включите AIRoute");
    }
    match phase {
        LinkPhase::Online => None,
        LinkPhase::Starting | LinkPhase::Checking => Some("Установить можно, когда проверим связь"),
        _ => Some("Чтобы установить, дождитесь связи"),
    }
}

/// Что сейчас с инструментом, который уже установлен.
pub fn tool_verdict(tool: ToolView, on: bool, chosen: bool, program: &str) -> Verdict {
    if tool.connected && tool.running {
        return Verdict::new(Tone::Warn, "Открыт сейчас", "Откройте заново, чтобы пошёл через прокси");
    }
    if tool.connected {
        return Verdict::new(Tone::Good, "Подключён", "");
    }
    if !on {
        return Verdict::new(Tone::Idle, "Установлен", "Подключится вместе с AIRoute");
    }
    if !chosen {
        return Verdict::new(Tone::Idle, "Установлен", format!("Подключится, когда включите «{program}»"));
    }
    Verdict::new(Tone::Warn, "Не подключён", format!("Выключите и снова включите «{program}»"))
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
    fn an_app_offer_says_the_size_and_what_windows_will_ask() {
        let offer = |way| Some(AppOffer { id: AppId::Claude, size_mb: 320, way, store: false });
        assert_eq!(install_label(offer(Way::AsksWindows)), "Установить (320 МБ)");
        assert_eq!(install_label(offer(Way::Page)), "Открыть страницу загрузки");
        assert!(offer_text(offer(Way::AsksWindows)).contains("Windows спросит"));
        assert!(!offer_text(offer(Way::Direct)).contains("Windows"));
        assert!(stage_text(Stage::Install, Some(Way::AsksWindows)).contains("нажмите «Да»"));
        assert_eq!(install_label(None), "Установить");
    }

    #[test]
    fn a_running_app_installer_is_not_cancelled() {
        for stage in [Stage::Prepare, Stage::Download, Stage::Wait] {
            assert!(cancellable(AppId::Cursor.into(), stage), "{stage:?}");
        }
        assert!(!cancellable(AppId::Cursor.into(), Stage::Install) && cancellable(Tool::CodexCli.into(), Stage::Install));
        // было: кнопка «Отмена» оставалась при подключении и ничего не делала
        for target in [AppId::Cursor.into(), Tool::CodexCli.into()] {
            assert!(!cancellable(target, Stage::Connect), "{target:?}");
        }
    }

    #[test]
    fn an_installed_tool_asks_for_a_restart_or_explains_why_it_is_not_connected() {
        let tool = ToolView { installed: true, connected: true, running: false };
        let why = |v: Verdict| v.why.unwrap_or_default();
        assert_eq!(tool_verdict(tool, true, true, "Claude").word, "Подключён");
        assert!(why(tool_verdict(ToolView { running: true, ..tool }, true, true, "Claude")).contains("Откройте заново"));
        let apart = ToolView { connected: false, ..tool };
        assert!(why(tool_verdict(apart, false, true, "Claude")).contains("вместе с AIRoute"));
        assert!(why(tool_verdict(apart, true, false, "Claude")).contains("«Claude»"));
    }
}
