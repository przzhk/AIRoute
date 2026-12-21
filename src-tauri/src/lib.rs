//! AIRoute 2: окно, трей, релей, проверки и уведомления.

use airoute_core::apply::{apply_all, suspend};
use airoute_core::relay::{relay_alive, request_quit};
use airoute_core::check::{self, CheckItem, BLOCKED};
use airoute_core::config::{self, Config, ProxyEntry, GROUPS, PRESETS};
use airoute_core::platform::{self, APPS};
use airoute_core::proxy::parse_proxy;
use airoute_core::relay::{pick_port, Relay};
use airoute_core::singbox::SingBox;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

/// Состояние локального релея. Интеграции включаются только в состоянии Ready.
#[derive(Clone, Debug, PartialEq)]
pub enum RelayState {
    Starting,
    Ready(u16),
    Failed(String),
    Stopped,
}

// Общая очередь применения и публикации настроек. Сетевые проверки выполняются вне блокировки.
static APPLY: Mutex<()> = Mutex::new(());
static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn apply_guard() -> std::sync::MutexGuard<'static, ()> {
    APPLY.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct AppState {
    relay: Mutex<Option<Relay>>,
    relay_state: Mutex<RelayState>,
    listener: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    singbox: SingBox,
    latency: Mutex<VecDeque<(i64, Option<u64>)>>,
    country: Mutex<String>,
    ip: Mutex<String>,
    last_ok: Mutex<Option<bool>>,
    checks: Mutex<Vec<CheckItem>>,
}

/// Журнал запуска: пишется с первых строк main, ещё до окна и настроек.
pub fn startup_log(s: &str) {
    let line = format!("{} [{}] {s}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), std::process::id());
    let mut paths = vec![config::app_dir().join("startup.log")];
    paths.push(std::env::temp_dir().join("AIRoute-startup.log"));
    for p in paths {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = f.write_all(line.as_bytes());
            break;
        }
    }
}

/// Окно с ошибкой Windows (работает даже без окна программы и без WebView2).
pub fn error_box(title: &str, text: &str) {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(h: isize, text: *const u16, cap: *const u16, t: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (w(text), w(title));
        unsafe {
            MessageBoxW(0, t.as_ptr(), c.as_ptr(), 0x10 | 0x0004_0000);
        }
    }
    #[cfg(not(windows))]
    eprintln!("{title}: {text}");
}

#[cfg(windows)]
unsafe extern "system" fn on_crash(info: *const *const u32) -> i32 {
    // EXCEPTION_POINTERS -> EXCEPTION_RECORD: первым полем идёт код исключения
    let code = if info.is_null() || (*info).is_null() { 0 } else { *(*info) };
    let what = match code {
        0xC000_0005 => "обращение к недоступной памяти",
        0xC000_00FD => "переполнение стека",
        0xC000_0409 => "аварийная остановка",
        0xC000_0135 => "не найдена DLL",
        _ => "сбой",
    };
    startup_log(&format!("АВАРИЯ: {what}, код 0x{code:08X}"));
    error_box(
        "AIRoute аварийно закрылся",
        &format!("{what} (код 0x{code:08X}).\n\nЖурнал: {}", config::app_dir().join("startup.log").display()),
    );
    1 // EXCEPTION_EXECUTE_HANDLER
}

/// Любая паника записывается в журнал и показывается окном, а не закрывает программу молча.
pub fn install_crash_guard() {
    #[cfg(windows)]
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetUnhandledExceptionFilter(f: Option<unsafe extern "system" fn(*const *const u32) -> i32>) -> usize;
        }
        SetUnhandledExceptionFilter(Some(on_crash));
    }
    startup_log(&format!(
        "=== запуск AIRoute {} · {} · аргументы: {:?}",
        env!("CARGO_PKG_VERSION"),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        std::env::args().skip(1).collect::<Vec<_>>()
    ));
    std::panic::set_hook(Box::new(|info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "неизвестная ошибка".into());
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        startup_log(&format!("ПАНИКА в потоке {thread}: {msg} ({at})"));
        // фоновые задачи не роняют программу и не показывают окна; главный поток — показывает
        if thread == "main" {
            error_box(
                "AIRoute не запустился",
                &format!("{msg}\n\nПодробности в журнале:\n{}", config::app_dir().join("startup.log").display()),
            );
        }
    }));
}

fn log_line(s: &str) {
    startup_log(s);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::log_path()) {
        let _ = writeln!(f, "{} {s}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn load() -> Result<Config, String> {
    let mut c = Config::load()?;
    c.ensure_token();
    Ok(c)
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if load().map(|c| c.notify).unwrap_or(true) {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

// ---------- состояние для окна ----------

#[derive(Serialize)]
struct ProxyView {
    id: String,
    name: String,
    scheme: String,
    display: String,
    active: bool,
    incomplete: bool,
}

#[derive(Serialize)]
struct AppView {
    id: &'static str,
    name: &'static str,
    running: bool,
    routed: bool,
}

fn app_group(id: &str) -> (&'static str, bool) {
    match id {
        "claude" => ("claude", false),
        "chatgpt" => ("openai", false),
        "antigravity" => ("antigravity", false),
        "cursor" => ("cursor", true),
        _ => ("", false),
    }
}

fn state_json(app: &AppHandle, c: &Config) -> Value {
    let st = app.state::<AppState>();
    let rs = st.relay_state.lock().unwrap().clone();
    let relay_alive = rs == RelayState::Ready(c.relay_port) && listener_running(app);
    let pac = platform::pac_active(c.relay_port);
    let relay_error = match &rs {
        RelayState::Failed(e) => e.clone(),
        RelayState::Stopped => "Локальный релей AIRoute остановлен".into(),
        RelayState::Ready(_) if c.system_pac && !pac => "Не удалось подтвердить применение PAC в Windows".into(),
        RelayState::Ready(_) if !c.system_pac && pac => "Windows всё ещё использует PAC AIRoute".into(),
        _ => String::new(),
    };
    let on = routing_active(relay_alive, pac, c.proxies.len());
    track_on(on);
    let apps: Vec<AppView> = APPS
        .iter()
        .map(|a| {
            let (g, preset) = app_group(a.id);
            let enabled = if preset { *c.presets.get(g).unwrap_or(&false) } else { *c.groups.get(g).unwrap_or(&false) };
            AppView { id: a.id, name: a.name, running: platform::app_running(a.id), routed: on && enabled }
        })
        .collect();
    let proxies: Vec<ProxyView> = c
        .proxies
        .iter()
        .map(|e| ProxyView {
            id: e.id.clone(),
            name: if e.name.is_empty() { e.proxy.display() } else { e.name.clone() },
            scheme: e.proxy.scheme.clone(),
            display: e.proxy.display(),
            active: c.active_proxy().is_some_and(|a| a.id == e.id),
            incomplete: e.proxy.incomplete(),
        })
        .collect();
    json!({
        "proxies": proxies,
        "active": c.active_proxy().map(|e| e.id.clone()),
        "failover": c.failover,
        "relayPort": c.relay_port,
        "relayAlive": relay_alive,
        "relayError": relay_error,
        "on": on,
        "systemPAC": c.system_pac,
        "systemPACNow": pac,
        "revision": REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        "claudeCode": c.claude_code,
        "codexCLI": c.codex_cli,
        "codexInstalled": airoute_core::integrations::find_real_codex().is_some(),
        "antigravity": c.antigravity,
        "antigravityInstalled": airoute_core::integrations::antigravity_installed(),
        "envVars": c.env_vars,
        "autostart": app.autolaunch().is_enabled().unwrap_or(c.autostart),
        "autoCheckMin": c.auto_check_min,
        "notify": c.notify,
        "theme": c.theme,
        "updateUrl": c.update_url,
        "setupDone": c.setup_done,
        "groups": GROUPS,
        "groupsOn": c.groups,
        "presets": PRESETS,
        "presetsOn": c.presets,
        "extraDomains": c.extra_domains.join("\n"),
        "domains": c.domains(),
        "apps": apps,
        "country": st.country.lock().unwrap().clone(),
        "ip": st.ip.lock().unwrap().clone(),
        "version": env!("CARGO_PKG_VERSION"),
        "onSince": ON_SINCE.load(std::sync::atomic::Ordering::SeqCst),
        "configDir": config::app_dir(),
    })
}

fn push_state(app: &AppHandle) {
    let _guard = apply_guard();
    if let Ok(c) = load() {
        let _ = app.emit("state", state_json(app, &c));
        refresh_tray(app);
    }
}

/// Меню трея меняем только в главном потоке, чтобы не было взаимной блокировки.
fn refresh_tray(app: &AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || { if let Ok(c) = load() { update_tray(&a, &c); } });
}

fn sync_singbox(app: &AppHandle, c: &Config) -> Vec<String> {
    let st = app.state::<AppState>();
    let ports = st.relay.lock().unwrap().as_ref().map(|r| r.vless_ports.clone());
    match ports {
        Some(p) => st.singbox.sync(&c.proxies, &p),
        None => vec![],
    }
}

fn listener_running(app: &AppHandle) -> bool {
    app.state::<AppState>().listener.lock().unwrap().as_ref().is_some_and(|task| !task.inner().is_finished())
}

fn routing_active(ready: bool, pac: bool, proxies: usize) -> bool {
    ready && pac && proxies > 0
}

fn active_now(app: &AppHandle, c: &Config) -> bool {
    let ready = *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Ready(c.relay_port);
    routing_active(ready && listener_running(app), platform::pac_active(c.relay_port), c.proxies.len())
}

fn reconcile(app: &AppHandle) {
    let _guard = apply_guard();
    if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
        return;
    }
    match load() {
        Ok(c) => { post_apply(app, &c); }
        Err(e) => {
            log_line(&e);
            for msg in suspend(&Config::default()) {
                log_line(&msg);
            }
        }
    }
}

/// После изменения настроек: sing-box, системные настройки, окно и трей. Конфигурацию не пишет.
fn post_apply(app: &AppHandle, c: &Config) -> Value {
    let ready = *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Ready(c.relay_port);
    let mut msgs = sync_singbox(app, c);
    msgs.extend(apply_all(c, ready && listener_running(app)));
    for m in &msgs {
        log_line(m);
    }
    let s = state_json(app, c);
    let _ = app.emit("state", s.clone());
    refresh_tray(app);
    json!({"state": s, "msgs": msgs})
}

/// Изменить настройки (атомарно: прочитать, изменить, сохранить) и применить.
/// Ошибка сохранения возвращается окну, система при этом не меняется.
fn commit(app: &AppHandle, f: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Value, String> {
    let _guard = apply_guard();
    if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
        return Err("AIRoute завершает работу".into());
    }
    let (c, _) = Config::update(f).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    Ok(post_apply(app, &c))
}

// ---------- команды окна ----------

#[tauri::command]
async fn get_state(app: AppHandle) -> Result<Value, String> {
    // При запуске поток применения рассылает WM_SETTINGCHANGE. Поток
    // окна должен обрабатывать сообщения, пока запрос ждёт блокировку.
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = apply_guard();
        Ok(state_json(&app, &load()?))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn parse_proxy_cmd(raw: String) -> Result<Value, String> {
    let p = parse_proxy(&raw)?;
    Ok(json!({"display": p.display(), "scheme": p.scheme}))
}

#[tauri::command]
fn add_proxy(app: AppHandle, raw: String, name: String) -> Result<Value, String> {
    let p = parse_proxy(&raw)?;
    let mut name = name.trim().to_string();
    if name.is_empty() && p.scheme == "vless" {
        name = airoute_core::vless::parse_vless(&raw).map(|v| v.name).unwrap_or_default();
    }
    commit(&app, |c| {
        if name.is_empty() {
            name = format!("Прокси {}", c.proxies.len() + 1);
        }
        let id = config::new_id();
        c.proxies.push(ProxyEntry { id: id.clone(), name, proxy: p });
        if c.proxies.len() == 1 {
            c.active = id;
        }
        Ok(())
    })
}

#[tauri::command]
fn update_proxy(app: AppHandle, id: String, raw: String, name: String) -> Result<Value, String> {
    let parsed = if raw.trim().is_empty() { None } else { Some(parse_proxy(&raw)?) };
    commit(&app, |c| {
        let e = c.proxies.iter_mut().find(|e| e.id == id).ok_or("прокси не найден")?;
        if let Some(p) = parsed {
            e.proxy = p;
        }
        if !name.trim().is_empty() {
            e.name = name.trim().to_string();
        }
        Ok(())
    })
}

#[tauri::command]
fn remove_proxy(app: AppHandle, id: String) -> Result<Value, String> {
    let mut v = commit(&app, |c| {
        c.proxies.retain(|e| e.id != id);
        if c.active == id {
            c.active = c.proxies.first().map(|e| e.id.clone()).unwrap_or_default();
        }
        if c.proxies.is_empty() {
            // без прокси интеграции не нужны: выключаем, система вернётся как была
            c.paused_integrations = None;
            c.system_pac = false;
            c.claude_code = false;
            c.codex_cli = false;
            c.antigravity = false;
            c.env_vars = false;
        }
        Ok(())
    })?;
    if let Some(m) = v["msgs"].as_array_mut() {
        m.push(json!("Прокси удалён."));
    }
    Ok(v)
}

#[tauri::command]
fn set_active(app: AppHandle, id: String) -> Result<Value, String> {
    commit(&app, |c| {
        if !c.proxies.iter().any(|e| e.id == id) {
            return Err("прокси не найден".into());
        }
        c.active = id;
        Ok(())
    })
}

#[tauri::command]
fn move_proxy(app: AppHandle, id: String, up: bool) -> Result<Value, String> {
    commit(&app, |c| {
        if let Some(i) = c.proxies.iter().position(|e| e.id == id) {
            let j = if up { i.checked_sub(1) } else { (i + 1 < c.proxies.len()).then_some(i + 1) };
            if let Some(j) = j {
                c.proxies.swap(i, j);
            }
        }
        Ok(())
    })
}

#[tauri::command]
async fn ping_proxy(app: AppHandle, id: String) -> Result<u64, String> {
    let c = load()?;
    let e = c.proxies.iter().find(|e| e.id == id).ok_or("прокси не найден")?.clone();
    let ports = app.state::<AppState>().relay.lock().unwrap().as_ref().map(|r| r.vless_ports.clone()).ok_or("релей не запущен")?;
    let t = std::time::Instant::now();
    let _s = airoute_core::relay::open_tunnel(&e.proxy, &ports, &e.id, "api.anthropic.com:443", Duration::from_secs(10)).await?;
    Ok(t.elapsed().as_millis() as u64)
}

#[tauri::command]
fn set_option(app: AppHandle, name: String, value: Value) -> Result<Value, String> {
    let b = value.as_bool().unwrap_or(false);
    if name == "autostart" {
        let al = app.autolaunch();
        let r = if b { al.enable() } else { al.disable() };
        r.map_err(|e| format!("Автозапуск: {e}"))?;
    }
    commit(&app, |c| {
        // Состояние окна могло устареть во время запуска или восстановления.
        let b = if name == "togglePower" { !active_now(&app, c) } else { b };
        if b && c.proxies.is_empty() && ["power", "togglePower", "systemPAC", "claudeCode", "codexCLI", "antigravity", "envVars"].contains(&name.as_str()) {
            return Err("Сначала добавьте прокси.".into());
        }
        if matches!(name.as_str(), "systemPAC" | "claudeCode" | "codexCLI" | "antigravity" | "envVars") {
            c.paused_integrations = None;
        }
        match name.as_str() {
            "power" | "togglePower" => c.power(b, || (
                airoute_core::integrations::claude_settings_path().parent().is_some_and(|p| p.exists()),
                airoute_core::integrations::find_real_codex().is_some(),
            )),
            "systemPAC" => c.system_pac = b,
            "claudeCode" => c.claude_code = b,
            "codexCLI" => c.codex_cli = b,
            "antigravity" => c.antigravity = b,
            "envVars" => c.env_vars = b,
            "failover" => c.failover = b,
            "notify" => c.notify = b,
            "setupDone" => c.setup_done = b,
            "autoCheckMin" => c.auto_check_min = value.as_u64().unwrap_or(10).clamp(0, 1440) as u32,
            "theme" => c.theme = value.as_str().unwrap_or("system").to_string(),
            "autostart" => c.autostart = b,
            n if n.starts_with("group:") => {
                c.groups.insert(n[6..].to_string(), b);
            }
            n if n.starts_with("preset:") => {
                c.presets.insert(n[7..].to_string(), b);
            }
            _ => return Err(format!("неизвестная настройка {name}")),
        }
        Ok(())
    })
}

#[tauri::command]
fn set_extra_domains(app: AppHandle, text: String) -> Result<Value, String> {
    let mut bad = vec![];
    let list: Vec<String> = text
        .split(['\n', ',', ' ', ';', '\r'])
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| {
            let d = config::normalize_domain(s);
            if d.is_none() {
                bad.push(s.to_string());
            }
            d
        })
        .collect();
    let mut v = commit(&app, |c| {
        c.extra_domains = list;
        Ok(())
    })?;
    if !bad.is_empty() {
        if let Some(m) = v["msgs"].as_array_mut() {
            m.push(json!(format!("Пропустил, не похоже на адрес: {}", bad.join(", "))));
        }
    }
    Ok(v)
}

#[tauri::command]
async fn run_checks(app: AppHandle) -> Result<Vec<CheckItem>, String> {
    let c = load()?;
    let items = check::run_checks(&c).await;
    let st = app.state::<AppState>();
    for it in &items {
        if it.id == "country" && it.status != "warn" {
            *st.country.lock().unwrap() = it.text.split_whitespace().next().unwrap_or("").to_string();
        }
        if it.id == "conn" && it.status == "ok" {
            *st.ip.lock().unwrap() = it.text.trim_start_matches("Внешний IP: ").to_string();
        }
    }
    *st.checks.lock().unwrap() = items.clone();
    push_state(&app);
    Ok(items)
}

#[tauri::command]
async fn run_speed() -> Result<f64, String> {
    check::speed(load()?.relay_port).await
}

#[tauri::command]
fn get_stats(app: AppHandle) -> Value {
    let st = app.state::<AppState>();
    let snap = st.relay.lock().unwrap().as_ref().map(|r| serde_json::to_value(r.stats.snapshot()).unwrap());
    snap.unwrap_or(json!({"active": 0, "total_up": 0, "total_down": 0, "hosts": [], "log": []}))
}

#[tauri::command]
fn reset_stats(app: AppHandle) {
    if let Some(r) = app.state::<AppState>().relay.lock().unwrap().as_ref() {
        r.stats.reset();
    }
}

#[tauri::command]
fn get_latency(state: State<AppState>) -> Vec<(i64, Option<u64>)> {
    state.latency.lock().unwrap().iter().cloned().collect()
}

#[tauri::command]
async fn restart_app(app: AppHandle, id: String) -> Result<String, String> {
    let r = tauri::async_runtime::spawn_blocking(move || platform::restart_app(&id)).await.map_err(|e| e.to_string())?;
    push_state(&app);
    r
}

#[tauri::command]
async fn launch_app(app: AppHandle, id: String) -> Result<String, String> {
    let r = tauri::async_runtime::spawn_blocking(move || platform::launch_app(&id)).await.map_err(|e| e.to_string())?;
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        push_state(&a);
    });
    r
}

/// С какого момента прокси для программ включён (мс с 1970), 0 — выключен.
static ON_SINCE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn track_on(on: bool) {
    use std::sync::atomic::Ordering;
    if on {
        let _ = ON_SINCE.compare_exchange(0, chrono::Utc::now().timestamp_millis(), Ordering::SeqCst, Ordering::SeqCst);
    } else {
        ON_SINCE.store(0, Ordering::SeqCst);
    }
}

#[tauri::command]
fn turn_off(app: AppHandle) -> Result<Value, String> {
    commit(&app, |c| {
        c.paused_integrations = None;
        c.system_pac = false;
        c.claude_code = false;
        c.codex_cli = false;
        c.antigravity = false;
        c.env_vars = false;
        Ok(())
    })
}

#[tauri::command]
fn open_log() {
    let p = config::log_path();
    if !p.exists() {
        let _ = std::fs::write(&p, "");
    }
    platform::open_path(&p);
}

#[tauri::command]
fn open_dir() {
    platform::open_path(&config::app_dir());
}

#[tauri::command]
fn export_settings(path: String, with_passwords: bool) -> Result<String, String> {
    let c = load()?;
    let body = serde_json::to_vec_pretty(&c.export_json(with_passwords)).map_err(|e| e.to_string())?;
    airoute_core::owned::write_atomic(std::path::Path::new(&path), &body)?;
    Ok(if with_passwords {
        "Настройки сохранены вместе с паролями и ссылками VLESS. Храните файл в надёжном месте.".into()
    } else {
        "Настройки сохранены без паролей и ссылок VLESS.".into()
    })
}

#[tauri::command]
fn import_settings(app: AppHandle, path: String) -> Result<Value, String> {
    let b = std::fs::read(&path).map_err(|e| format!("файл не открывается: {e}"))?;
    let inc = Config::parse_import(&b)?;
    let mut incomplete = 0;
    let mut v = commit(&app, |c| {
        let (m, n) = c.merge_import(inc);
        *c = m;
        incomplete = n;
        Ok(())
    })?;
    if let Some(m) = v["msgs"].as_array_mut() {
        m.push(json!("Настройки загружены."));
        if incomplete > 0 {
            m.push(json!(format!("У {incomplete} прокси нет пароля или ссылки VLESS: удалите их и добавьте заново с полными данными.")));
        }
    }
    Ok(v)
}

/// Откуда брать обновления, если в настройках ничего не указано: релизы на GitHub.
const DEFAULT_UPDATE_URL: &str = "https://github.com/przzhk/AIRoute/releases/latest/download/latest.json";

/// Почему источник обновлений не подошёл. Внутри подробности для журнала.
#[derive(Debug)]
enum SourceError {
    /// Сервер не ответил.
    Silent(String),
    /// Ответил, но это не файл обновлений.
    NotUpdates(String),
}

impl SourceError {
    fn details(&self) -> &str {
        match self {
            SourceError::Silent(s) | SourceError::NotUpdates(s) => s,
        }
    }
}

impl From<tauri_plugin_updater::Error> for SourceError {
    fn from(e: tauri_plugin_updater::Error) -> Self {
        match &e {
            tauri_plugin_updater::Error::Reqwest(r) if !r.is_decode() => SourceError::Silent(e.to_string()),
            _ => SourceError::NotUpdates(e.to_string()),
        }
    }
}

/// Свой адрес обновлений из настроек. None: поле пустое, обновления берутся с GitHub.
fn parse_update_url(raw: &str) -> Result<Option<url::Url>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match url::Url::parse(raw) {
        Ok(u) if u.scheme() == "https" && u.has_host() => Ok(Some(u)),
        _ => Err("Адрес обновлений должен начинаться с https://. Оставьте поле пустым, чтобы брать обновления с GitHub.".into()),
    }
}

async fn check_once(app: &AppHandle, url: &url::Url, proxy: Option<url::Url>) -> Result<Option<tauri_plugin_updater::Update>, SourceError> {
    // Не останавливаем релей до скачивания, проверки подписи и распаковки.
    // Замена hook требует сохранить штатную очистку Tauri.
    let owner = app.clone();
    let mut b = app
        .updater_builder()
        .on_before_exit(move || {
            shutdown(&owner);
            owner.cleanup_before_exit();
        })
        .endpoints(vec![url.clone()])?;
    if let Some(p) = proxy {
        b = b.proxy(p);
    }
    let updater = b.build()?;
    match tokio::time::timeout(Duration::from_secs(20), updater.check()).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(SourceError::Silent("нет ответа за 20 секунд".into())),
    }
}

/// Спрашивает один источник: сначала напрямую, потом через свой же прокси.
async fn check_source(app: &AppHandle, url: &url::Url, relay_port: u16) -> Result<Option<tauri_plugin_updater::Update>, SourceError> {
    let direct = match check_once(app, url, None).await {
        Ok(u) => return Ok(u),
        Err(e) => e,
    };
    let Ok(proxy) = format!("http://127.0.0.1:{relay_port}").parse() else { return Err(direct) };
    let via = match check_once(app, url, Some(proxy)).await {
        Ok(u) => return Ok(u),
        Err(e) => e,
    };
    let text = format!("{}; через прокси: {}", direct.details(), via.details());
    Err(match (direct, via) {
        (SourceError::Silent(_), SourceError::Silent(_)) => SourceError::Silent(text),
        _ => SourceError::NotUpdates(text),
    })
}

struct Found {
    update: Option<tauri_plugin_updater::Update>,
    /// Адрес из настроек не подошёл, поэтому ответ взят с GitHub.
    fallback: bool,
}

/// Ищет обновление по адресу из настроек, а если он не указан или не работает, то на GitHub.
async fn find_update(app: &AppHandle) -> Result<Found, String> {
    let c = load()?;
    let mut fallback = false;
    match parse_update_url(&c.update_url) {
        Ok(None) => {}
        Ok(Some(url)) => match check_source(app, &url, c.relay_port).await {
            Ok(update) => return Ok(Found { update, fallback }),
            Err(e) => {
                log_line(&format!("обновление: адрес из настроек не подошёл, проверяю на GitHub: {}", e.details()));
                fallback = true;
            }
        },
        Err(e) => {
            log_line(&format!("обновление: {e}"));
            fallback = true;
        }
    }
    let github: url::Url = DEFAULT_UPDATE_URL.parse().map_err(|e| format!("адрес обновлений: {e}"))?;
    match check_source(app, &github, c.relay_port).await {
        Ok(update) => Ok(Found { update, fallback }),
        Err(e) => {
            log_line(&format!("обновление: GitHub: {}", e.details()));
            Err(match e {
                SourceError::Silent(_) => "Не удалось проверить обновления: GitHub не отвечает. Проверьте интернет и попробуйте ещё раз.",
                SourceError::NotUpdates(_) => "Не удалось проверить обновления: GitHub прислал неожиданный ответ. Попробуйте позже.",
            }
            .into())
        }
    }
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Value, String> {
    let f = find_update(&app).await?;
    Ok(match f.update {
        Some(u) => json!({"available": true, "version": u.version, "notes": u.body, "fallback": f.fallback}),
        None => json!({"available": false, "fallback": f.fallback}),
    })
}

/// Сохраняет свой адрес обновлений, только если по нему действительно лежит файл обновлений.
#[tauri::command]
async fn set_update_url(app: AppHandle, url: String) -> Result<Value, String> {
    if let Some(u) = parse_update_url(&url)? {
        let port = load()?.relay_port;
        if let Err(e) = check_source(&app, &u, port).await {
            log_line(&format!("обновление: адрес {u} не сохранён: {}", e.details()));
            return Err(match e {
                SourceError::Silent(_) => "Этот адрес не отвечает, поэтому не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub.",
                SourceError::NotUpdates(_) => "По этому адресу нет файла обновлений AIRoute, поэтому он не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub.",
            }
            .into());
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        commit(&app, |c| {
            c.update_url = url.trim().to_string();
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let u = find_update(&app).await?.update.ok_or("Обновлений нет")?;
    u.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

/// Настоящие значки программ: из их exe или из пакета Microsoft Store. Кэшируются в папке icons.
#[tauri::command]
async fn get_app_icons(refresh: bool) -> std::collections::HashMap<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        let dir = config::app_dir().join("icons-v2"); // v2: ChatGPT и Codex теперь одно приложение
        let _ = std::fs::create_dir_all(&dir);
        let mut out = std::collections::HashMap::new();
        for a in APPS {
            let f = dir.join(format!("{}.png", a.id));
            let png = if !refresh && f.is_file() {
                std::fs::read(&f).ok()
            } else {
                let p = platform::app_icon_png(a.id);
                if let Some(b) = &p {
                    let _ = std::fs::write(&f, b);
                }
                p
            };
            if let Some(b) = png {
                out.insert(a.id.to_string(), format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
            }
        }
        out
    })
    .await
    .unwrap_or_default()
}

/// Какие из известных программ установлены на компьютере.
#[tauri::command]
async fn get_installed_apps() -> std::collections::HashMap<String, bool> {
    tauri::async_runtime::spawn_blocking(platform::installed_apps).await.unwrap_or_default()
}

static UI_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn ui_ready(window: tauri::WebviewWindow) {
    if window.label() == "main" {
        UI_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    startup_log(&format!("интерфейс загрузился ({})", window.label()));
}

#[tauri::command]
fn ui_error(window: tauri::WebviewWindow, msg: String) {
    startup_log(&format!("ошибка интерфейса ({}): {msg}", window.label()));
}

#[tauri::command]
fn toggle_mini(app: AppHandle) {
    toggle_mini_window(&app);
}

#[tauri::command]
fn show_main(app: AppHandle) {
    show_main_window(&app);
}

// ---------- окна, трей ----------

fn show_main_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn toggle_mini_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window("mini") else { return };
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    if let Ok(Some(m)) = w.primary_monitor() {
        let wa = m.work_area();
        let sz = w.outer_size().unwrap_or(tauri::PhysicalSize::new(340, 236));
        let x = wa.position.x + wa.size.width as i32 - sz.width as i32 - 16;
        let y = wa.position.y + wa.size.height as i32 - sz.height as i32 - 16;
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
    let _ = w.show();
    let _ = w.set_focus();
}

static TRAY_ITEMS: Mutex<Option<(CheckMenuItem<tauri::Wry>, Submenu<tauri::Wry>)>> = Mutex::new(None);

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let c = load().unwrap_or_default();
    let show = MenuItem::with_id(app, "show", "Открыть AIRoute", true, None::<&str>)?;
    let mini = MenuItem::with_id(app, "mini", "Мини-окно", true, None::<&str>)?;
    let power = CheckMenuItem::with_id(app, "power", "Прокси для программ", true, active_now(app, &c), None::<&str>)?;
    let proxies = Submenu::with_id(app, "proxies", "Сменить прокси", true)?;
    let check = MenuItem::with_id(app, "check", "Проверить прокси", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &mini, &PredefinedMenuItem::separator(app)?, &power, &proxies, &check, &PredefinedMenuItem::separator(app)?, &quit])?;
    *TRAY_ITEMS.lock().unwrap() = Some((power, proxies));
    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("AIRoute")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| {
            let id = ev.id().as_ref().to_string();
            match id.as_str() {
                "show" => show_main_window(app),
                "mini" => toggle_mini_window(app),
                "power" => {
                    let _ = set_option(app.clone(), "togglePower".into(), Value::Null);
                }
                "check" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let items = run_checks(app.clone()).await.unwrap_or_default();
                        let bad: Vec<String> = items.iter().filter(|i| i.status == "fail").map(|i| format!("{}: {}", i.name, i.text)).collect();
                        if bad.is_empty() {
                            notify(&app, "Прокси работает", &items.iter().map(|i| i.text.clone()).take(2).collect::<Vec<_>>().join(" · "));
                        } else {
                            notify(&app, "С прокси что-то не так", &bad.join("\n"));
                        }
                        let _ = app.emit("checks", items);
                    });
                }
                "quit" => {
                    shutdown(app);
                    app.exit(0);
                }
                p if p.starts_with("px:") => {
                    let _ = set_active(app.clone(), p[3..].to_string());
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                let app = tray.app_handle();
                match app.get_webview_window("main") {
                    Some(w) if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) => {
                        let _ = w.hide();
                    }
                    _ => show_main_window(app),
                }
            }
        })
        .build(app)?;
    update_tray(app, &c);
    Ok(())
}

fn update_tray(app: &AppHandle, c: &Config) {
    let g = TRAY_ITEMS.lock().unwrap();
    let Some((power, sub)) = g.as_ref() else { return };
    let active = active_now(app, c);
    let _ = power.set_checked(active);
    while let Ok(Some(_)) = sub.remove_at(0) {}
    for e in &c.proxies {
        let active = c.active_proxy().is_some_and(|a| a.id == e.id);
        let label = if e.name.is_empty() { e.proxy.display() } else { e.name.clone() };
        if let Ok(it) = CheckMenuItem::with_id(app, format!("px:{}", e.id), label, true, active, None::<&str>) {
            let _ = sub.append(&it);
        }
    }
    if let Some(t) = app.tray_by_id("main") {
        let tip = match (active, c.active_proxy()) {
            (true, Some(e)) => format!("AIRoute: включено · {}", if e.name.is_empty() { e.proxy.display() } else { e.name.clone() }),
            _ => "AIRoute: выключено".into(),
        };
        let _ = t.set_tooltip(Some(tip));
    }
}

fn shutdown(app: &AppHandle) {
    let _guard = apply_guard();
    if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
        return;
    }
    set_relay_state(app, RelayState::Stopped);
    stop_listener(app);
    let c = load().unwrap_or_else(|e| {
        log_line(&format!("при закрытии настройки не прочитаны: {e}"));
        Config::default()
    });
    for m in suspend(&c) {
        log_line(&format!("при закрытии: {m}"));
    }
    app.state::<AppState>().singbox.stop_all();
}

/// Режим --uninstall: деинсталлятор вызывает его перед удалением файлов. Закрывает работающую копию
/// и возвращает настройки Windows и программ. Окон не показывает: удаление может идти без пользователя.
pub fn release_system() {
    let c = load().unwrap_or_else(|e| {
        startup_log(&format!("при удалении настройки не прочитаны: {e}"));
        Config::default()
    });
    let asked = request_quit(c.relay_port, &c.token);
    let wait = Duration::from_secs(if asked { 10 } else { 0 });
    let closed = platform::wait_own_copies(wait);
    startup_log(&format!("удаление: просьба закрыться принята={asked}, закрылась сама={closed}"));
    // после штатного закрытия возвращать уже нечего, а после аварийного это сделает только этот вызов
    for m in suspend(&c) {
        startup_log(&format!("при удалении: {m}"));
    }
}

fn stop_listener(app: &AppHandle) {
    let st = app.state::<AppState>();
    if let Some(task) = st.listener.lock().unwrap().take() {
        task.abort();
    }
    *st.relay.lock().unwrap() = None;
}

// ---------- локальный релей ----------

fn set_relay_state(app: &AppHandle, st: RelayState) {
    *app.state::<AppState>().relay_state.lock().unwrap() = st;
}

/// Запускает релей и ждёт, пока он ответит на /health. Только после этого он считается готовым.
fn start_relay(app: &AppHandle, preferred: u16) -> Result<u16, String> {
    {
        let _guard = apply_guard();
        if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
            return Err("AIRoute завершает работу".into());
        }
        set_relay_state(app, RelayState::Starting);
    }
    let r = (|| {
        let (std_ln, port) = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
            rt.block_on(async {
                let (ln, port) = pick_port(preferred).await?;
                Ok::<_, String>((ln.into_std().map_err(|e| e.to_string())?, port))
            })
        })
        .join()
        .unwrap_or_else(|_| Err("сбой при выборе порта".into()))?;
        std_ln.set_nonblocking(true).map_err(|e| format!("порт {port}: {e}"))?;
        let guard = apply_guard();
        if *app.state::<AppState>().relay_state.lock().unwrap() != RelayState::Starting {
            return Err("Запуск отменён".into());
        }
        Config::update(|c| {
            c.relay_port = port;
            Ok(())
        })
        .map_err(|e| format!("не удалось сохранить порт релея: {e}"))?;
        let h2 = app.clone();
        let mut relay = Relay::new(port, Arc::new(|s: String| log_line(&s)));
        let owner = app.clone();
        relay.on_quit = Some(Arc::new(move || {
            shutdown(&owner);
            owner.exit(0);
        }));
        relay.on_switch = Some(Arc::new(move |id: String| {
            let name = load().ok().and_then(|c| c.proxies.iter().find(|e| e.id == id).map(|e| e.name.clone())).unwrap_or(id);
            notify(&h2, "Переключился на запасной прокси", &format!("Основной не ответил, теперь работает «{name}»."));
            push_state(&h2);
        }));
        *app.state::<AppState>().relay.lock().unwrap() = Some(relay.clone());
        let task = tauri::async_runtime::spawn(async move {
            match tokio::net::TcpListener::from_std(std_ln) {
                Ok(ln) => relay.serve(ln).await,
                Err(e) => log_line(&format!("релей не запустился: {e}")),
            }
        });
        *app.state::<AppState>().listener.lock().unwrap() = Some(task);
        drop(guard);
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            if !listener_running(app) {
                break;
            }
            if relay_alive(port) && listener_running(app) {
                return Ok(port);
            }
            if matches!(*app.state::<AppState>().relay_state.lock().unwrap(), RelayState::Failed(_) | RelayState::Stopped) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(format!("релей на порту {port} не ответил"))
    })();
    let _guard = apply_guard();
    if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
        return Err("Запуск отменён".into());
    }
    if r.is_err() {
        stop_listener(app);
    }
    match &r {
        Ok(p) => set_relay_state(app, RelayState::Ready(*p)),
        Err(e) => set_relay_state(app, RelayState::Failed(e.clone())),
    }
    r
}

/// Релей перестал отвечать: снимаем интеграции, сообщаем и пробуем поднять заново (не больше трёх раз).
fn relay_lost(app: &AppHandle, port: u16, why: String) {
    {
        let _guard = apply_guard();
        let st = app.state::<AppState>();
        if *st.relay_state.lock().unwrap() != RelayState::Ready(port) {
            return;
        }
        set_relay_state(app, RelayState::Failed(why.clone()));
        stop_listener(app);
    }
    log_line(&why);
    reconcile(app);
    for attempt in 1..=3 {
        std::thread::sleep(Duration::from_secs(2 * attempt));
        if *app.state::<AppState>().relay_state.lock().unwrap() == RelayState::Stopped {
            return;
        }
        match start_relay(app, port) {
            Ok(_) => {
                reconcile(app);
                return;
            }
            Err(e) => log_line(&format!("релей не удалось перезапустить: {e}")),
        }
    }
    reconcile(app);
    notify(app, "AIRoute: ошибка релея", "Локальный релей не запустился. Проверьте настройки сети.");
}

// ---------- фоновые задачи ----------

fn start_background(app: AppHandle) {
    // сторож релея: два промаха подряд — релей считается упавшим
    let a = app.clone();
    std::thread::spawn(move || {
        let mut misses = 0;
        let mut last_pac = None;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let st = a.state::<AppState>().relay_state.lock().unwrap().clone();
            if let RelayState::Ready(port) = st {
                if !listener_running(&a) {
                    misses = 0;
                    relay_lost(&a, port, "Локальный релей остановился".into());
                } else if relay_alive(port) {
                    let pac = platform::pac_active(port);
                    if last_pac.replace(pac) != Some(pac) {
                        push_state(&a);
                    }
                    misses = 0;
                } else {
                    misses += 1;
                    if misses >= 2 {
                        misses = 0;
                        relay_lost(&a, port, format!("релей на порту {port} перестал отвечать"));
                    }
                }
            }
        }
    });
    // задержка каждые 5 секунд
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let relay = a.state::<AppState>().relay.lock().unwrap().clone();
            let has = load().map(|c| !c.proxies.is_empty()).unwrap_or(false);
            if let (Some(r), true) = (relay, has) {
                let v = check::latency(&r).await.ok();
                let st = a.state::<AppState>();
                {
                    let mut l = st.latency.lock().unwrap();
                    l.push_back((chrono::Utc::now().timestamp_millis(), v));
                    while l.len() > 120 {
                        l.pop_front();
                    }
                }
                let _ = a.emit("latency", (chrono::Utc::now().timestamp_millis(), v));
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
    // статистика каждые 2 секунды
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let _ = a.emit("stats", get_stats(a.clone()));
        }
    });
    // обновления: через полминуты после запуска, потом раз в 6 часов
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut told = String::new();
        loop {
            match find_update(&a).await {
                Ok(Found { update: Some(u), .. }) => {
                    let _ = a.emit("update", json!({"version": u.version, "notes": u.body}));
                    if told != u.version {
                        told = u.version.clone();
                        log_line(&format!("обновление: есть версия {}", u.version));
                        notify(&a, &format!("Вышла AIRoute {}", u.version), "Нажми «Обновить» в окне программы.");
                    }
                }
                Ok(_) => {}
                Err(e) => log_line(&format!("обновление: {e}")),
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
    // автопроверка: связь и страна
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        loop {
            let c = load().unwrap_or_default();
            if !c.proxies.is_empty() && c.auto_check_min > 0 {
                let st = a.state::<AppState>();
                match check::ip_and_country(c.relay_port).await {
                    Ok((ip, country)) => {
                        let prev = st.country.lock().unwrap().clone();
                        let was_ok = *st.last_ok.lock().unwrap();
                        *st.ip.lock().unwrap() = ip;
                        *st.country.lock().unwrap() = country.clone();
                        *st.last_ok.lock().unwrap() = Some(true);
                        if was_ok == Some(false) {
                            notify(&a, "Прокси снова работает", &format!("Страна IP: {country}"));
                        }
                        if !prev.is_empty() && !country.is_empty() && prev != country {
                            notify(&a, "Сменилась страна прокси", &format!("Было {prev}, стало {country}."));
                        }
                        if BLOCKED.contains(&country.as_str()) && prev != country {
                            notify(&a, "Страна прокси не подходит", &format!("{country}: Claude, ChatGPT и Google там не работают."));
                        }
                    }
                    Err(e) => {
                        let was = st.last_ok.lock().unwrap().replace(false);
                        if was != Some(false) {
                            notify(&a, "Прокси не отвечает", &e);
                            log_line(&format!("автопроверка: {e}"));
                        }
                    }
                }
                push_state(&a);
            }
            let mins = load().map(|c| c.auto_check_min).unwrap_or(10).max(1) as u64;
            tokio::time::sleep(Duration::from_secs(mins * 60)).await;
        }
    });
}

pub fn run() {
    let hidden = std::env::args().any(|a| a == "--hidden");
    startup_log(if hidden { "режим: в трее без окна" } else { "режим: с окном" });
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            startup_log("второй запуск: показываю окно уже работающей копии");
            show_main_window(app)
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, Some(vec!["--hidden"])))
        .manage(AppState {
            relay: Mutex::new(None),
            relay_state: Mutex::new(RelayState::Starting),
            listener: Mutex::new(None),
            singbox: SingBox::new(find_singbox()),
            latency: Mutex::new(VecDeque::new()),
            country: Mutex::new(String::new()),
            ip: Mutex::new(String::new()),
            last_ok: Mutex::new(None),
            checks: Mutex::new(vec![]),
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            startup_log("этап 1: окна и плагины созданы, читаю настройки");
            let c = match load() {
                Ok(c) => c,
                Err(e) => {
                    startup_log(&format!("настройки не читаются: {e}"));
                    error_box("AIRoute", &format!("{e}\n\nПрограмма откроется с настройками по умолчанию."));
                    Config::default()
                }
            };
            // окно показываем сразу, до всего остального, чтобы сбой ниже не оставил программу невидимой
            if let Some(w) = app.get_webview_window("main") {
                if !hidden {
                    let _ = w.center();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                let w2 = w.clone();
                w.on_window_event(move |ev| {
                    if let WindowEvent::CloseRequested { api, .. } = ev {
                        api.prevent_close();
                        let _ = w2.hide();
                    }
                });
                if std::env::args().any(|a| a == "--devtools") {
                    w.open_devtools();
                }
            } else {
                startup_log("главное окно не создано");
            }
            if let Some(w) = app.get_webview_window("mini") {
                let w2 = w.clone();
                w.on_window_event(move |ev| match ev {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let _ = w2.hide();
                    }
                    WindowEvent::Focused(false) => {
                        let _ = w2.hide();
                    }
                    _ => {}
                });
            }
            startup_log("этап 2: окно показано, запускаю релей");
            app.state::<AppState>().singbox.set_log(Arc::new(|s: String| log_line(&s)));
            app.state::<AppState>().singbox.cleanup_stale();
            // релей и системные настройки — в отдельном потоке: окно не ждёт проверки готовности
            let h = handle.clone();
            let pref = c.relay_port;
            std::thread::spawn(move || {
                startup_log("этап 3: релей, sing-box и системные настройки");
                match start_relay(&h, pref) {
                    Ok(port) => {
                        startup_log(&format!("релей 127.0.0.1:{port} готов"));
                        reconcile(&h);
                    }
                    Err(e) => {
                        startup_log(&format!("релей не запустился: {e}"));
                        // снимаем всё, что AIRoute мог оставить, чтобы система не смотрела на мёртвый порт
                        reconcile(&h);
                        notify(&h, "AIRoute: прокси не работает", &format!("Не запустился локальный релей: {e}. Проверьте настройки сети."));
                    }
                }
            });
            startup_log("этап 4: трей");
            if let Err(e) = build_tray(&handle) {
                startup_log(&format!("трей не создан: {e}"));
            }
            start_background(handle.clone());
            // если интерфейс так и не загрузился — сказать об этом, а не показывать пустое окно
            if !hidden {
                let h3 = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(15));
                    if !UI_READY.load(std::sync::atomic::Ordering::SeqCst) {
                        startup_log("интерфейс не загрузился за 15 секунд");
                        error_box(
                            "AIRoute",
                            &format!(
                                "Окно открылось, но интерфейс не загрузился.\nЧаще всего это из-за Microsoft Edge WebView2: установите или обновите его с сайта Microsoft и запустите AIRoute снова.\n\nЖурнал: {}",
                                config::app_dir().join("startup.log").display()
                            ),
                        );
                        show_main_window(&h3);
                    }
                });
            }
            startup_log("запуск завершён");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state, parse_proxy_cmd, add_proxy, update_proxy, remove_proxy, set_active, move_proxy, ping_proxy,
            set_option, set_extra_domains, run_checks, run_speed, get_stats, reset_stats, get_latency, restart_app,
            turn_off, open_log, open_dir, export_settings, import_settings, check_update, set_update_url, install_update, toggle_mini, show_main,
            ui_ready, ui_error, get_app_icons, get_installed_apps, launch_app
        ])
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            startup_log(&format!("Tauri не запустился: {e}"));
            error_box(
                "AIRoute не запустился",
                &format!(
                    "{e}\n\nЕсли речь о WebView2 — установите Microsoft Edge WebView2 Runtime с сайта Microsoft.\nЖурнал: {}",
                    config::app_dir().join("startup.log").display()
                ),
            );
            return;
        }
    };
    app.run(|app, ev| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = ev {
                if code.is_none() {
                    api.prevent_exit(); // окно закрыли — остаёмся в трее
                } else {
                    shutdown(app);
                }
            }
        });
}

fn find_singbox() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    for n in ["sing-box.exe", "sing-box"] {
        let p = dir.join(n);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_requires_live_listener_applied_pac_and_proxy() {
        assert!(routing_active(true, true, 1));
        assert!(!routing_active(false, true, 1));
        assert!(!routing_active(true, false, 1));
        assert!(!routing_active(true, true, 0));
    }

    #[test]
    fn simultaneous_apply_cannot_overtake_prior_change() {
        let first = apply_guard();
        let blocked = std::thread::spawn(|| APPLY.try_lock().is_err()).join().unwrap();
        assert!(blocked);
        drop(first);
        assert!(APPLY.try_lock().is_ok());
    }

    #[test]
    fn update_address_is_optional_and_https_only() {
        assert!(parse_update_url("  ").unwrap().is_none());
        assert_eq!(parse_update_url(&format!(" {DEFAULT_UPDATE_URL} ")).unwrap().unwrap().as_str(), DEFAULT_UPDATE_URL);
        for bad in ["http://example.com/latest.json", "github.com/przzhk/AIRoute", "latest.json", "https://", "file:///C:/latest.json"] {
            assert!(parse_update_url(bad).unwrap_err().contains("https://"), "{bad}");
        }
    }

    #[test]
    fn page_without_version_is_not_an_update_file() {
        let e = serde_json::from_str::<ProbeRelease>(r#"{"payload":{},"meta":{}}"#).unwrap_err();
        assert!(matches!(SourceError::from(tauri_plugin_updater::Error::from(e)), SourceError::NotUpdates(_)));
        assert!(matches!(SourceError::from(tauri_plugin_updater::Error::ReleaseNotFound), SourceError::NotUpdates(_)));
    }

    #[derive(Debug, serde::Deserialize)]
    struct ProbeRelease {
        #[allow(dead_code)]
        version: String,
    }
}
