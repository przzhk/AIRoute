//! Установка Claude Code и Codex CLI по кнопке и подключение тех, что появились без AIRoute.

use crate::diag::log_line;
use crate::pipeline::{commit, reconcile};
use crate::queue::in_settings;
use crate::state::{load, lock, AppState};
use airoute_core::integrations;
use airoute_core::link::LinkPhase;
use airoute_core::tools::computer::ThisComputer;
use airoute_core::tools::install::{install, Cancel, Setup, Stage};
use airoute_core::tools::{self, Places, Tool};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// Идущие установки: не больше одной на программу, с кнопкой отмены.
static RUNNING: Mutex<Vec<(Tool, Cancel)>> = Mutex::new(Vec::new());

/// Место идущей установки. Освобождается при любом её исходе.
struct Installing(Tool);

impl Installing {
    fn begin(tool: Tool) -> Result<(Installing, Cancel), String> {
        let mut running = lock(&RUNNING);
        if running.iter().any(|r| r.0 == tool) {
            return Err(format!("{} уже устанавливается.", tool.name()));
        }
        let cancel = Cancel::default();
        running.push((tool, cancel.clone()));
        Ok((Installing(tool), cancel))
    }
}

impl Drop for Installing {
    fn drop(&mut self) {
        lock(&RUNNING).retain(|r| r.0 != self.0);
    }
}

/// Скачивать можно только через работающий прокси: мимо него издатель увидел бы настоящий адрес.
fn gate(system_pac: bool, phase: LinkPhase, relay_ready: bool, tool: Tool) -> Result<(), String> {
    if !system_pac {
        return Err(format!("Сначала включите AIRoute: {} скачивается только через ваш прокси.", tool.name()));
    }
    if phase != LinkPhase::Online || !relay_ready {
        return Err("Связи через прокси сейчас нет. Дождитесь, пока AIRoute подключится, и попробуйте ещё раз.".into());
    }
    Ok(())
}

/// Группа адресов, с переключателем которой идёт программа.
fn group(tool: Tool) -> &'static str {
    match tool {
        Tool::ClaudeCode => "claude",
        Tool::CodexCli => "openai",
    }
}

/// Чем закончилась установка для окна: программа на месте, осталось сказать, работает ли она через прокси.
fn connect_result(connected: bool, system_pac: bool, tool: Tool, problems: &[String]) -> Result<(), String> {
    let name = tool.name();
    match (connected, system_pac) {
        (true, _) => Ok(()),
        // выключили, пока шла установка
        (false, false) => Err(format!("{name} установлен. Через прокси он пойдёт, когда вы включите AIRoute.")),
        (false, true) => Err(format!("{name} установлен, но подключить его не получилось. {}", problems.join(" ")).trim_end().to_string()),
    }
}

/// Событие "install".
#[derive(Clone, Serialize)]
struct InstallEvent {
    tool: Tool,
    stage: Stage,
    percent: Option<u8>,
}

#[tauri::command]
pub(crate) async fn install_tool(app: AppHandle, tool: Tool) -> Result<(), String> {
    let (_installing, cancel) = Installing::begin(tool)?;
    // страница ждёт конца установки: пока она идёт, скрытое окно из памяти не убирается
    let _window = crate::window::hold();
    let c = load()?;
    let phase = lock(&app.state::<AppState>().link).phase;
    gate(c.system_pac, phase, app.state::<AppState>().relay_ready(c.relay_port), tool)?;

    let window = app.clone();
    let progress = move |stage, percent| {
        let _ = window.emit("install", InstallEvent { tool, stage, percent });
    };
    let setup = tauri::async_runtime::spawn_blocking(move || Setup::official(c.relay_port)).await.map_err(|e| e.to_string())?;
    log_line(&format!("установка {}: начата", tool.name()));
    match install(tool, &setup, &ThisComputer, &progress, &cancel).await {
        Ok(path) => log_line(&format!("установка {}: поставлен в {}", tool.name(), path.display())),
        Err(e) => {
            log_line(&format!("установка {}: {e}", tool.name()));
            return Err(e);
        }
    }

    progress(Stage::Connect, None);
    in_settings(app, move |app| {
        // установку просил человек: её переключатель включается, и программа сразу подключается
        let applied = commit(app, |c| {
            c.groups.insert(group(tool).into(), true);
            Ok(())
        })?;
        let c = load()?;
        let connected = match tool {
            Tool::ClaudeCode => integrations::claude_connected(c.relay_port),
            Tool::CodexCli => integrations::codex_connected(c.relay_port),
        };
        connect_result(connected, c.system_pac, tool, &applied.msgs)
    })
    .await
}

#[tauri::command]
pub(crate) fn cancel_install(tool: Tool) {
    for (_, cancel) in lock(&RUNNING).iter().filter(|r| r.0 == tool) {
        cancel.cancel();
    }
}

/// Что из программ и их папок сейчас есть на компьютере.
type Present = [bool; 4];

fn present() -> Present {
    let p = Places::system();
    [
        tools::find(Tool::ClaudeCode, &p).is_some(),
        tools::find(Tool::CodexCli, &p).is_some(),
        p.home.join(".claude").is_dir(),
        p.codex_home.is_dir(),
    ]
}

static SEEN: Mutex<Option<Present>> = Mutex::new(None);

/// true — набор изменился с прошлого раза (или это первый взгляд).
fn changed(seen: &Mutex<Option<Present>>, now: Present) -> bool {
    lock(seen).replace(now) != Some(now)
}

/// Окно получило фокус: если Claude Code или Codex поставили сами, пока AIRoute работал, подключаем их.
pub(crate) fn on_focus(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // пока релей не готов, применение сняло бы все подключения; при его запуске оно и так выполняется
        let ready = load().is_ok_and(|c| app.state::<AppState>().relay_ready(c.relay_port));
        if ready && changed(&SEEN, present()) {
            let owner = app.clone();
            app.state::<AppState>().settings.post(move || reconcile(&owner));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installing_needs_a_working_proxy() {
        let tool = Tool::ClaudeCode;
        assert_eq!(gate(true, LinkPhase::Online, true, tool), Ok(()));
        assert!(gate(false, LinkPhase::Online, true, tool).unwrap_err().starts_with("Сначала включите AIRoute"));
        for phase in [LinkPhase::Off, LinkPhase::Starting, LinkPhase::Checking, LinkPhase::Reconnecting, LinkPhase::Offline, LinkPhase::Blocked] {
            assert!(gate(true, phase, true, tool).unwrap_err().starts_with("Связи через прокси сейчас нет"), "{phase:?}");
        }
        assert!(gate(true, LinkPhase::Online, false, tool).is_err());
    }

    #[test]
    fn an_installed_but_not_connected_tool_is_explained() {
        let tool = Tool::CodexCli;
        assert_eq!(connect_result(true, true, tool, &[]), Ok(()));
        assert!(connect_result(false, false, tool, &[]).unwrap_err().contains("когда вы включите AIRoute"));
        assert_eq!(connect_result(false, true, tool, &[]).unwrap_err(), "Codex CLI установлен, но подключить его не получилось.");
        assert!(connect_result(false, true, tool, &["Файл занят.".into()]).unwrap_err().ends_with("не получилось. Файл занят."));
    }

    #[test]
    fn one_installation_per_tool_at_a_time() {
        let (first, cancel) = Installing::begin(Tool::CodexCli).unwrap();
        assert!(Installing::begin(Tool::CodexCli).is_err_and(|e| e == "Codex CLI уже устанавливается."));
        let other = Installing::begin(Tool::ClaudeCode).unwrap();
        cancel_install(Tool::CodexCli);
        drop((first, cancel, other));
        assert!(Installing::begin(Tool::CodexCli).is_ok());
    }

    #[test]
    fn a_new_tool_is_noticed_once() {
        let seen = Mutex::new(None);
        let nothing = [false; 4];
        let installed = [true, false, false, false];
        assert!(changed(&seen, nothing));
        assert!(!changed(&seen, nothing));
        assert!(changed(&seen, installed));
        assert!(!changed(&seen, installed));
    }

    #[test]
    fn event_is_what_the_window_reads() {
        let event = InstallEvent { tool: Tool::ClaudeCode, stage: Stage::Download, percent: Some(7) };
        assert_eq!(serde_json::to_value(event).unwrap(), serde_json::json!({"tool": "claudeCode", "stage": "download", "percent": 7}));
    }
}
