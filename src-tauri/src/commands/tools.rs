//! Установка программ по кнопке и подключение Claude Code и Codex CLI, которые появились без AIRoute.

use crate::diag::log_line;
use crate::options::apply_option;
use crate::pipeline::{commit, reconcile};
use crate::queue::in_settings;
use crate::state::{load, lock, notify, AppState};
use crate::view::push_state;
use airoute_contract::{AppId, AppOffer, InstallProgress, Installable};
use airoute_core::config::{relay_url, Config};
use airoute_core::integrations::{self, JsonFieldStore};
use airoute_core::link::LinkPhase;
use airoute_core::owned::Store;
use airoute_core::platform;
use airoute_core::tools::computer::ThisComputer;
use airoute_core::tools::desktop;
use airoute_core::tools::install::{install, Cancel, Machine, Setup, Stage};
use airoute_core::tools::{self, stale, Places, Tool};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// Идущие установки: не больше одной на программу, с кнопкой отмены.
static RUNNING: Mutex<Vec<(Installable, Cancel)>> = Mutex::new(Vec::new());

/// Место идущей установки. Освобождается при любом её исходе.
struct Installing(Installable);

impl Installing {
    fn begin(target: Installable) -> Result<(Installing, Cancel), String> {
        let mut running = lock(&RUNNING);
        if running.iter().any(|r| r.0 == target) {
            return Err(format!("{} уже устанавливается.", tools::name(target)));
        }
        let cancel = Cancel::default();
        running.push((target, cancel.clone()));
        Ok((Installing(target), cancel))
    }
}

impl Drop for Installing {
    fn drop(&mut self) {
        lock(&RUNNING).retain(|r| r.0 != self.0);
    }
}

/// Скачивать можно только через работающий прокси: мимо него издатель увидел бы настоящий адрес.
fn gate(system_pac: bool, phase: LinkPhase, relay_ready: bool, target: Installable) -> Result<(), String> {
    if !system_pac {
        return Err(format!("Сначала включите AIRoute: {} скачивается только через ваш прокси.", tools::name(target)));
    }
    if phase != LinkPhase::Online || !relay_ready {
        return Err("Связи через прокси сейчас нет. Дождитесь, пока AIRoute подключится, и попробуйте ещё раз.".into());
    }
    Ok(())
}

/// Программа с окном, с переключателем которой идёт то, что ставится.
fn program(target: Installable) -> AppId {
    match target {
        Installable::Tool(Tool::ClaudeCode) => AppId::Claude,
        Installable::Tool(Tool::CodexCli) => AppId::ChatGpt,
        Installable::App(app) => app,
    }
}

/// Что из настроек после применения действительно стоит: кому мало системного прокси, тот без них идёт напрямую.
struct Stored {
    claude: bool,
    codex: bool,
    ide: bool,
    env: bool,
}

impl Stored {
    fn read(c: &Config) -> Stored {
        let port = c.relay_port;
        Stored {
            claude: integrations::claude_connected(port),
            codex: integrations::codex_connected(port),
            ide: ide_connected(&integrations::antigravity_ide_settings_path(), port),
            env: platform::get_user_env_opt("HTTPS_PROXY").is_ok_and(|v| v == Some(relay_url(port))),
        }
    }
}

/// Редактор Antigravity IDE берёт прокси из своих настроек. Его папки нет — писать было некуда, и это не сбой.
fn ide_connected(settings: &Path, port: u16) -> bool {
    if !settings.parent().and_then(Path::parent).is_some_and(Path::is_dir) {
        return true;
    }
    let store = JsonFieldStore { ns: "antigravity_ide".into(), path: settings.into(), jsonc: true, parent: None, backup_dir: Default::default() };
    let value = store.get("http.proxy").ok().flatten();
    value.and_then(|v| serde_json::from_str::<String>(&v).ok()) == Some(relay_url(port))
}

/// Чем закончилась установка для окна: программа на месте, осталось сказать, работает ли она через прокси.
fn connect_result(c: &Config, stored: &Stored, target: Installable, problems: &[String]) -> Result<(), String> {
    let name = tools::name(target);
    // выключили, пока шла установка
    if !c.system_pac {
        return Err(format!("{name} установлен. Через прокси он пойдёт, когда вы включите AIRoute."));
    }
    let connected = match target {
        Installable::Tool(Tool::ClaudeCode) => stored.claude,
        // codex внутри приложения ChatGPT читает тот же .env
        Installable::Tool(Tool::CodexCli) | Installable::App(AppId::ChatGpt) => stored.codex,
        Installable::App(AppId::Antigravity) => (!c.antigravity || stored.ide) && (!c.env_vars || stored.env),
        Installable::App(_) => true,
    };
    if !connected {
        return Err(format!("{name} установлен, но подключить его не получилось. {}", problems.join(" ")).trim_end().to_string());
    }
    // помощник Antigravity (language_server) PAC не читает, только переменные
    if target == Installable::App(AppId::Antigravity) && !c.env_vars {
        return Err(format!(
            "{name} установлен, но подключён не весь: его помощник не читает настройки прокси Windows. \
             Нажмите «⋯» → «Переменные HTTP_PROXY», включите «Задать в Windows» и перезапустите {name}."
        ));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn install_tool(app: AppHandle, tool: Installable) -> Result<(), String> {
    let (_installing, cancel) = Installing::begin(tool)?;
    // страница ждёт конца установки: пока она идёт, скрытое окно из памяти не убирается
    let _window = crate::window::hold();
    let c = load()?;
    let phase = lock(&app.state::<AppState>().link).phase;
    gate(c.system_pac, phase, app.state::<AppState>().relay_ready(c.relay_port), tool)?;

    let window = app.clone();
    let progress = move |stage, percent| {
        let _ = window.emit("install", InstallProgress { target: tool, stage, percent });
    };
    let setup = tauri::async_runtime::spawn_blocking(move || Setup::official(c.relay_port)).await.map_err(|e| e.to_string())?;
    let name = tools::name(tool);
    log_line(&format!("установка {name}: начата"));
    match install(tool, &setup, &ThisComputer, &progress, &cancel).await {
        Ok(Some(path)) => log_line(&format!("установка {name}: поставлен в {}", path.display())),
        Ok(None) => log_line(&format!("установка {name}: поставлен")),
        Err(e) => {
            log_line(&format!("установка {name}: {e}"));
            return Err(e);
        }
    }

    progress(Stage::Connect, None);
    in_settings(app, move |app| {
        // установку просил человек: переключатель программы включается, и она сразу идёт через прокси
        let route = program(tool).route();
        let applied = commit(app, |c| apply_option(c, &route, &Value::Bool(true), |_| false))?;
        let c = load()?;
        connect_result(&c, &Stored::read(&c), tool, &applied.errors)
    })
    .await
}

#[tauri::command]
pub(crate) fn cancel_install(tool: Installable) {
    for (_, cancel) in lock(&RUNNING).iter().filter(|r| r.0 == tool) {
        cancel.cancel();
    }
}

/// Как поставить каждую программу с окном на этом компьютере.
#[tauri::command]
pub(crate) async fn app_offers() -> Vec<AppOffer> {
    let offers = || {
        let can_elevate = ThisComputer.can_elevate();
        desktop::PROGRAMS.iter().map(|p| p.offer(can_elevate)).collect()
    };
    tauri::async_runtime::spawn_blocking(offers).await.unwrap_or_default()
}

/// Страница, где программу можно скачать самому (или её страница в Microsoft Store).
#[tauri::command]
pub(crate) fn open_download_page(app: AppId) {
    platform::open_path(Path::new(desktop::program(app).page));
}

/// Одно напоминание на включение: открытые раньше программы до перезапуска идут мимо прокси.
pub(crate) fn notice_stale(app: &AppHandle, on: bool, stale: &[AppId]) {
    static SAID: AtomicBool = AtomicBool::new(false);
    if let Some(text) = stale_notice(&SAID, on, stale) {
        notify(app, "AIRoute: перезапустите программы", &text);
    }
}

fn stale_notice(said: &AtomicBool, on: bool, stale: &[AppId]) -> Option<String> {
    if !on {
        said.store(false, Ordering::SeqCst);
    }
    if !on || stale.is_empty() || said.swap(true, Ordering::SeqCst) {
        return None;
    }
    // .env читает и codex, запущенный в терминале
    let name = |&app: &AppId| if app == AppId::ChatGpt { "ChatGPT и codex в терминале" } else { tools::name(app.into()) };
    let names = stale.iter().map(name).collect::<Vec<_>>().join(", ");
    Some(format!("Открыты раньше, чем AIRoute их подключил: {names}. До перезапуска они идут напрямую."))
}

/// Что из программ и их папок сейчас есть на компьютере и где эти папки. Только проверки файлов и реестра: смотрим раз в 5 секунд.
type Present = ([bool; 7], [PathBuf; 2]);

fn present(p: &Places, chatgpt: bool) -> Present {
    let there = [
        tools::find(Tool::ClaudeCode, p).is_some(),
        tools::find(Tool::CodexCli, p).is_some(),
        p.claude_home.is_dir(),
        p.codex_home.is_dir(),
        // приложению нужен .env ещё до первого запуска, а папки .codex тогда нет
        chatgpt,
        p.roaming.join("Antigravity").is_dir(),
        p.roaming.join("Antigravity IDE").is_dir(),
    ];
    (there, [p.claude_home.clone(), p.codex_home.clone()])
}

static SEEN: Mutex<Option<Present>> = Mutex::new(None);

/// true — набор изменился с прошлого раза (или это первый взгляд).
fn changed<T: PartialEq>(seen: &Mutex<Option<T>>, now: T) -> bool {
    let mut seen = lock(seen);
    let same = seen.as_ref() == Some(&now);
    *seen = Some(now);
    !same
}

/// Окно получило фокус или прошли очередные 5 секунд: если программу поставили мимо AIRoute, пока он работал,
/// подключаем её; если перезапустили ту, о которой напоминали, пометка в окне уходит сама.
pub(crate) fn check_programs(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if stale::restarted() {
            push_state(&app);
        }
        // пока релей не готов, применение сняло бы все подключения; при его запуске оно и так выполняется
        let ready = load().is_ok_and(|c| app.state::<AppState>().relay_ready(c.relay_port));
        if ready && changed(&SEEN, present(&Places::system(), platform::package_registered("chatgpt"))) {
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
        let tool = Installable::Tool(Tool::ClaudeCode);
        assert_eq!(gate(true, LinkPhase::Online, true, tool), Ok(()));
        assert!(gate(false, LinkPhase::Online, true, tool).unwrap_err().starts_with("Сначала включите AIRoute"));
        for phase in [LinkPhase::Off, LinkPhase::Starting, LinkPhase::Checking, LinkPhase::Reconnecting, LinkPhase::Offline, LinkPhase::Blocked] {
            assert!(gate(true, phase, true, tool).unwrap_err().starts_with("Связи через прокси сейчас нет"), "{phase:?}");
        }
        assert!(gate(true, LinkPhase::Online, false, tool).is_err());
    }

    const ALL_STORED: Stored = Stored { claude: true, codex: true, ide: true, env: true };

    #[test]
    fn an_installed_but_not_connected_tool_is_explained() {
        let tool = Installable::Tool(Tool::CodexCli);
        let on = Config { system_pac: true, ..Config::default() };
        let failed = Stored { codex: false, ..ALL_STORED };
        assert_eq!(connect_result(&on, &ALL_STORED, tool, &[]), Ok(()));
        assert!(connect_result(&Config::default(), &failed, tool, &[]).unwrap_err().contains("когда вы включите AIRoute"));
        assert_eq!(connect_result(&on, &failed, tool, &[]).unwrap_err(), "Codex CLI установлен, но подключить его не получилось.");
        assert!(connect_result(&on, &failed, tool, &["Файл занят.".into()]).unwrap_err().ends_with("не получилось. Файл занят."));
    }

    /// Было: программе с окном хватало системного прокси, и «установлен и подключён» показывалось при незаписанных настройках.
    #[test]
    fn a_desktop_program_is_connected_only_with_the_settings_it_needs() {
        let on = Config { system_pac: true, ..Config::default() };
        let chatgpt = connect_result(&on, &Stored { codex: false, ..ALL_STORED }, AppId::ChatGpt.into(), &["Codex CLI: нет доступа".into()]);
        assert!(chatgpt.unwrap_err().ends_with("Codex CLI: нет доступа"));
        let antigravity = |c: &Config, s: Stored| connect_result(c, &s, AppId::Antigravity.into(), &[]);
        assert!(antigravity(&on, ALL_STORED).unwrap_err().contains("«Задать в Windows»"), "помощник без переменных идёт напрямую");
        let full = Config { env_vars: true, ..on.clone() };
        assert_eq!(antigravity(&full, ALL_STORED), Ok(()));
        assert!(antigravity(&full, Stored { env: false, ..ALL_STORED }).is_err());
        // настройки редактора проверяются, только когда их просили
        assert_eq!(antigravity(&full, Stored { ide: false, ..ALL_STORED }), Ok(()));
        assert!(antigravity(&Config { antigravity: true, ..full }, Stored { ide: false, ..ALL_STORED }).is_err());
        let none = Stored { claude: false, codex: false, ide: false, env: false };
        assert_eq!(connect_result(&on, &none, AppId::Cursor.into(), &[]), Ok(()));
    }

    #[test]
    fn the_editor_is_checked_by_its_own_settings() {
        let d = tempfile::tempdir().unwrap();
        let settings = d.path().join("Antigravity IDE").join("User").join("settings.json");
        assert!(ide_connected(&settings, 18765), "редактора нет");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        assert!(!ide_connected(&settings, 18765), "редактор есть, а настроек прокси нет");
        std::fs::write(&settings, format!("{{\n  // своё\n  \"http.proxy\": \"{}\",\n}}", relay_url(18765))).unwrap();
        assert!(ide_connected(&settings, 18765));
    }

    #[test]
    fn what_is_installed_turns_on_its_program() {
        assert_eq!(program(Installable::Tool(Tool::CodexCli)).route(), AppId::ChatGpt.route());
        assert_eq!(program(AppId::Cursor.into()), AppId::Cursor);
    }

    #[test]
    fn one_installation_of_each_at_a_time() {
        let codex = Installable::Tool(Tool::CodexCli);
        let (first, cancel) = Installing::begin(codex).unwrap();
        assert!(Installing::begin(codex).is_err_and(|e| e == "Codex CLI уже устанавливается."));
        let others = (Installing::begin(Tool::ClaudeCode.into()).unwrap(), Installing::begin(AppId::ChatGpt.into()).unwrap());
        cancel_install(codex);
        drop((first, cancel, others));
        assert!(Installing::begin(codex).is_ok());
    }

    #[test]
    fn a_restart_is_asked_once_per_switch_on() {
        let said = AtomicBool::new(false);
        let both = [AppId::ChatGpt, AppId::Antigravity];
        assert_eq!(stale_notice(&said, true, &[]), None);
        let text = stale_notice(&said, true, &both).unwrap();
        assert!(text.contains("ChatGPT и codex в терминале, Antigravity"), "{text}");
        assert_eq!(stale_notice(&said, true, &both), None);
        // релей падал и поднялся: выключателя никто не трогал
        assert_eq!(stale_notice(&said, true, &[]), None);
        assert_eq!(stale_notice(&said, true, &both), None);
        assert_eq!(stale_notice(&said, false, &[]), None);
        assert!(stale_notice(&said, true, &both).is_some());
    }

    /// Было: приложение ChatGPT и редактор Antigravity IDE, поставленные мимо AIRoute, он не замечал.
    #[test]
    fn a_desktop_program_installed_meanwhile_is_noticed_without_focus() {
        let d = tempfile::tempdir().unwrap();
        let p = Places { home: d.path().join("home"), roaming: d.path().join("roaming"), codex_home: d.path().join("codex"), claude_home: d.path().join("claude"), ..Places::default() };
        let seen = Mutex::new(None);
        assert!(changed(&seen, present(&p, false)));
        assert!(!changed(&seen, present(&p, false)));
        assert!(changed(&seen, present(&p, true)), "поставили ChatGPT");
        std::fs::create_dir_all(p.roaming.join("Antigravity IDE")).unwrap();
        assert!(changed(&seen, present(&p, true)), "появились настройки редактора");
        assert!(!changed(&seen, present(&p, true)));
    }

    #[test]
    fn a_new_tool_is_noticed_once() {
        let seen = Mutex::new(None);
        let nothing = [false; 7];
        let installed = [true, false, false, false, false, false, false];
        assert!(changed(&seen, nothing));
        assert!(!changed(&seen, nothing));
        assert!(changed(&seen, installed));
        assert!(!changed(&seen, installed));
    }
}
