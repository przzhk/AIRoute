//! Every method of the protocol (src-tauri/src/commands).

use super::{load, log_line, App};
use crate::options::{self, apply_option};
use crate::protocol::{value, Call};
use airoute_contract::{
    exit_address, AppId, Applied, AppOffer, CheckItem, InstallProgress, Installable, OptionName, ParsedProxy, Reputation,
};
use airoute_core::config::{self, relay_url, Config};
use airoute_core::integrations::{self, JsonFieldStore};
use airoute_core::link::LinkPhase;
use airoute_core::owned::Store;
use airoute_core::platform::{self, APPS};
use airoute_core::proxy::parse_proxy;
use airoute_core::tools::computer::ThisComputer;
use airoute_core::tools::desktop;
use airoute_core::tools::install::{install, Cancel, Machine, Setup, Stage};
use airoute_core::tools::{self, stale, Places, Tool};
use airoute_core::{check, lock, reputation, route};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static INSTALLING: Mutex<Vec<(Installable, Cancel)>> = Mutex::new(Vec::new());

struct Installing(Installable);

impl Installing {
    fn begin(target: Installable) -> Result<(Installing, Cancel), String> {
        let mut running = lock(&INSTALLING);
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
        lock(&INSTALLING).retain(|r| r.0 != self.0);
    }
}

fn program(target: Installable) -> AppId {
    match target {
        Installable::Tool(Tool::ClaudeCode) => AppId::Claude,
        Installable::Tool(Tool::CodexCli) => AppId::ChatGpt,
        Installable::App(app) => app,
    }
}

fn ide_connected(settings: &Path, port: u16) -> bool {
    if !settings.parent().and_then(Path::parent).is_some_and(Path::is_dir) {
        return true;
    }
    let store = JsonFieldStore { ns: "antigravity_ide".into(), path: settings.into(), jsonc: true, parent: None, backup_dir: Default::default() };
    let value = store.get("http.proxy").ok().flatten();
    value.and_then(|v| serde_json::from_str::<String>(&v).ok()) == Some(relay_url(port))
}

/// Did the installed program get connected: judged by what is really in its settings.
fn connect_result(c: &Config, target: Installable, problems: &[String]) -> Result<(), String> {
    let name = tools::name(target);
    if !c.system_pac {
        return Err(format!("{name} установлен. Через прокси он пойдёт, когда вы включите AIRoute."));
    }
    let port = c.relay_port;
    let env = || platform::get_user_env_opt("HTTPS_PROXY").is_ok_and(|v| v == Some(relay_url(port)));
    let connected = match target {
        Installable::Tool(Tool::ClaudeCode) => integrations::claude_connected(port),
        Installable::Tool(Tool::CodexCli) | Installable::App(AppId::ChatGpt) => integrations::codex_connected(port),
        Installable::App(AppId::Antigravity) => {
            (!c.antigravity || ide_connected(&integrations::antigravity_ide_settings_path(), port)) && (!c.env_vars || env())
        }
        Installable::App(_) => true,
    };
    if !connected {
        return Err(format!("{name} установлен, но подключить его не получилось. {}", problems.join(" ")).trim_end().to_string());
    }
    if target == Installable::App(AppId::Antigravity) && !c.env_vars {
        return Err(format!(
            "{name} установлен, но подключён не весь: его помощник не читает системные настройки прокси. \
             Включите переменные HTTP_PROXY и перезапустите {name}."
        ));
    }
    Ok(())
}

type Present = ([bool; 7], [PathBuf; 2]);

fn present(p: &Places, chatgpt: bool) -> Present {
    let there = [
        tools::find(Tool::ClaudeCode, p).is_some(),
        tools::find(Tool::CodexCli, p).is_some(),
        p.claude_home.is_dir(),
        p.codex_home.is_dir(),
        chatgpt,
        p.roaming.join("Antigravity").is_dir(),
        p.roaming.join("Antigravity IDE").is_dir(),
    ];
    (there, [p.claude_home.clone(), p.codex_home.clone()])
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn tail(key: &str) -> String {
    key.chars().skip(key.chars().count().saturating_sub(4)).collect()
}

fn load_app_icons(refresh: bool) -> HashMap<String, String> {
    use base64::Engine;
    let dir = config::app_dir().join("icons-v3");
    let _ = std::fs::create_dir_all(&dir);
    let mut out = HashMap::new();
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
}

impl App {
    /// Newly installed programs get connected without a restart of AIRoute.
    pub(super) fn check_programs(self: &Arc<Self>) {
        static SEEN: Mutex<Option<Present>> = Mutex::new(None);
        let app = self.clone();
        self.rt.spawn_blocking(move || {
            if stale::restarted() {
                app.push_state();
            }
            if !load().is_ok_and(|c| app.relay_ready(c.relay_port)) {
                return;
            }
            let found = present(&Places::system(), platform::package_registered("chatgpt"));
            let changed = lock(&SEEN).replace(found.clone()) != Some(found);
            if changed {
                let owner = app.clone();
                app.settings.post(move || owner.reconcile());
            }
        });
    }

    fn published(&self) -> Result<Applied, String> {
        let _guard = self.apply_guard();
        let c = load()?;
        Ok(Applied { state: self.publish_state(&c), msgs: vec![], errors: vec![] })
    }

    /// A change of the config, on the settings thread, with an optional message.
    async fn change(
        self: &Arc<Self>,
        msg: Option<String>,
        f: impl FnOnce(&mut Config) -> Result<(), String> + Send + 'static,
    ) -> Result<Value, String> {
        let mut applied = self.in_settings(move |app| app.commit(f)).await?;
        applied.msgs.extend(msg);
        value(applied)
    }

    async fn check_proxy(self: &Arc<Self>) -> Result<Vec<CheckItem>, String> {
        let c = load()?;
        let checks = check::run_checks(&c).await;
        if let Some(country) = checks.country {
            *lock(&self.country) = country;
        }
        if let Some(ip) = checks.ip {
            *lock(&self.ip) = ip;
        }
        self.blocking(|app| app.push_state()).await?;
        if let Some(link) = self.link() {
            link.recheck();
        }
        Ok(checks.items)
    }

    /// The exit address, when it is known for the current proxy.
    fn exit(&self) -> Option<(String, String)> {
        let phase = lock(&self.link).phase;
        let (ip, country) = (lock(&self.ip).clone(), lock(&self.country).clone());
        exit_address(phase, &ip, &country)?;
        Some((ip, country))
    }

    fn known_reputation(&self, c: &Config) -> Reputation {
        let report = self.exit().and_then(|(ip, _)| reputation::peek(&config::app_dir(), &ip, now()));
        Reputation { report, key_tail: tail(&c.proxycheck_key) }
    }

    async fn install_program(self: &Arc<Self>, tool: Installable) -> Result<(), String> {
        let (_installing, cancel) = Installing::begin(tool)?;
        let c = load()?;
        let phase = lock(&self.link).phase;
        let name = tools::name(tool);
        if !c.system_pac {
            return Err(format!("Сначала включите AIRoute: {name} скачивается только через ваш прокси."));
        }
        if phase != LinkPhase::Online || !self.relay_ready(c.relay_port) {
            return Err("Связи через прокси сейчас нет. Дождитесь, пока AIRoute подключится, и попробуйте ещё раз.".into());
        }
        let out = self.out.clone();
        let progress = move |stage, percent| out.event("install", InstallProgress { target: tool, stage, percent });
        let setup = tokio::task::spawn_blocking(move || Setup::official(c.relay_port)).await.map_err(|e| e.to_string())?;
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
        self.in_settings(move |app| {
            let route = program(tool).route();
            let applied = app.commit(|c| apply_option(c, &route, &Value::Bool(true), |_| false))?;
            connect_result(&load()?, tool, &applied.errors)
        })
        .await
    }

    pub(super) async fn command(self: Arc<Self>, call: Call) -> Result<Value, String> {
        let unit = Ok(Value::Null);
        match call {
            Call::Hello { .. } | Call::Shutdown { .. } => Err("handled by the protocol".into()),
            Call::GetState {} => {
                let state = self.blocking(|app| {
                    let _guard = app.apply_guard();
                    load().map(|c| app.state_view(&c))
                });
                value(state.await??)
            }
            Call::ParseProxyCmd { raw } => value(ParsedProxy { display: parse_proxy(&raw)?.display() }),
            Call::AddProxy { raw, name } => {
                let (p, name) = options::parse_new(&raw, &name)?;
                self.change(None, move |c| options::add(c, p, name)).await
            }
            Call::UpdateProxy { id, raw, name } => {
                let parsed = if raw.trim().is_empty() { None } else { Some(parse_proxy(&raw)?) };
                self.change(None, move |c| options::update(c, &id, parsed, &name)).await
            }
            Call::RemoveProxy { id } => {
                self.change(Some("Прокси удалён.".into()), move |c| {
                    options::forget_proxy(c, &id);
                    Ok(())
                })
                .await
            }
            Call::SetActive { id } => self.change(None, move |c| options::choose(c, &id)).await,
            Call::MoveProxy { id, up } => {
                self.change(None, move |c| {
                    options::move_proxy(c, &id, up);
                    Ok(())
                })
                .await
            }
            Call::PingProxy { id } => {
                let c = load()?;
                let e = c.proxies.iter().find(|e| e.id == id).ok_or("прокси не найден")?.clone();
                let ports = self.singbox_ports().ok_or("релей не запущен")?;
                if e.proxy.via_singbox() {
                    ports.wait_start(&e.id, Duration::from_secs(10)).await;
                }
                let t = std::time::Instant::now();
                airoute_core::relay::open_tunnel(&e.proxy, &ports, &e.id, "api.anthropic.com:443", Duration::from_secs(10)).await?;
                value(t.elapsed().as_millis() as u64)
            }
            Call::SetOption { name, value: v } => {
                let option = name.parse::<OptionName>();
                let applied = self.in_settings(move |app| app.commit(|c| apply_option(c, &option?, &v, |c| app.active_now(c)))).await?;
                value(applied)
            }
            Call::SetExtraDomains { text } => {
                let (list, bad) = options::split_extra_domains(&text);
                let msg = (!bad.is_empty()).then(|| format!("Пропустил, не похоже на адрес: {}", bad.join(", ")));
                self.change(msg, move |c| {
                    c.extra_domains = list;
                    Ok(())
                })
                .await
            }
            Call::TurnOff {} => {
                self.change(None, |c| {
                    options::turn_everything_off(c);
                    Ok(())
                })
                .await
            }
            Call::RouteOf { address } => value(route::route_of(&load()?, &address)?),
            Call::ExportSettings { path, with_passwords } => {
                self.in_settings(move |_| {
                    let body = serde_json::to_vec_pretty(&load()?.export_json(with_passwords)).map_err(|e| e.to_string())?;
                    airoute_core::owned::write_atomic(Path::new(&path), &body)
                })
                .await?;
                value(options::export_message(with_passwords))
            }
            Call::ImportSettings { path } => {
                let applied = self.in_settings(move |app| {
                    let bytes = std::fs::read(&path).map_err(|e| format!("файл не открывается: {e}"))?;
                    let incoming = Config::parse_import(&bytes)?;
                    let mut incomplete = 0;
                    let mut applied = app.commit(|c| {
                        let (merged, n) = c.merge_import(incoming);
                        *c = merged;
                        incomplete = n;
                        Ok(())
                    })?;
                    applied.msgs.push("Настройки загружены.".into());
                    if incomplete > 0 {
                        applied.msgs.push(format!(
                            "У {incomplete} прокси нет пароля или ссылки подключения: удалите их и добавьте заново с полными данными."
                        ));
                    }
                    Ok(applied)
                });
                value(applied.await?)
            }
            Call::OpenLog {} => {
                let path = config::log_path();
                if !path.exists() {
                    let _ = std::fs::write(&path, "");
                }
                platform::open_path(&path);
                unit
            }
            Call::OpenDir {} => {
                platform::open_path(&config::app_dir());
                unit
            }
            Call::RunChecks {} => value(self.check_proxy().await?),
            Call::RunSpeed {} => value(check::speed(load()?.relay_port).await?),
            Call::GetStats {} => {
                self.stats_wanted.store(true, Ordering::SeqCst);
                value(self.stats())
            }
            Call::ResetStats {} => {
                if let Some(r) = lock(&self.relay).as_ref() {
                    r.stats.reset();
                }
                unit
            }
            Call::GetLatency {} => value(lock(&self.latency).iter().copied().collect::<Vec<_>>()),
            Call::GetEvents {} => value(lock(&self.events).iter().rev().cloned().collect::<Vec<_>>()),
            Call::RetryLink {} => {
                if let Some(link) = self.link() {
                    link.retry();
                }
                unit
            }
            Call::ReleaseFrozen {} => {
                let applied = self.blocking(|app| {
                    app.link().ok_or("AIRoute ещё запускается")?.release();
                    app.published()
                });
                value(applied.await??)
            }
            Call::GetReputation {} => value(self.known_reputation(&load()?)),
            Call::CheckReputation {} => {
                let c = load()?;
                if c.proxies.is_empty() {
                    return Err("Сначала добавьте прокси.".into());
                }
                let (ip, country) = self.exit().ok_or("AIRoute ещё не знает адрес выхода этого прокси. Дождитесь проверки связи.")?;
                let client = check::client_via_relay(c.relay_port, reputation::TIMEOUT);
                let subject = reputation::Subject { ip: &ip, country: &country, key: &c.proxycheck_key };
                let unchanged = || load().is_ok_and(|after| after.active == c.active) && *lock(&self.ip) == ip;
                let services = reputation::Services::default();
                let report = reputation::check(&config::app_dir(), &services, &client, &subject, now(), unchanged).await?;
                value(Reputation { report: Some(report), key_tail: tail(&c.proxycheck_key) })
            }
            Call::SetReputationKey { key } => {
                let key = reputation::clean_key(&key)?;
                let known = self.in_settings(move |app| {
                    let (c, ()) = Config::update(|c| {
                        c.proxycheck_key = key;
                        Ok(())
                    })
                    .map_err(|e| format!("Не удалось сохранить ключ: {e}"))?;
                    reputation::forget_refusals(&config::app_dir());
                    Ok(app.known_reputation(&c))
                });
                value(known.await?)
            }
            Call::OpenReputationPage { page } => {
                platform::open_path(Path::new(page.url()));
                unit
            }
            Call::RestartApp { id } => {
                let said = self.blocking(move |app| {
                    let said = platform::restart_app(id.as_str());
                    app.push_state();
                    said
                });
                value(said.await??)
            }
            Call::LaunchApp { id } => {
                let said = self.blocking(move |_| platform::launch_app(id.as_str())).await?;
                let app = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    let _ = app.blocking(|app| app.push_state()).await;
                });
                value(said?)
            }
            Call::CloseApps { ids } => {
                let failed = self.blocking(move |app| {
                    let failed: Vec<String> = ids.iter().filter_map(|id| platform::close_app(id.as_str()).err()).collect();
                    app.push_state();
                    failed
                });
                let failed = failed.await?;
                if failed.is_empty() {
                    unit
                } else {
                    Err(failed.join(" "))
                }
            }
            Call::GetAppIcons { refresh } => value(self.blocking(move |_| load_app_icons(refresh)).await?),
            Call::GetInstalledApps {} => value(self.blocking(|_| platform::installed_apps()).await?),
            Call::CheckPrograms {} => {
                self.check_programs();
                unit
            }
            Call::InstallTool { tool } => self.install_program(tool).await.map(|()| Value::Null),
            Call::CancelInstall { tool } => {
                for (_, cancel) in lock(&INSTALLING).iter().filter(|r| r.0 == tool) {
                    cancel.cancel();
                }
                unit
            }
            Call::AppOffers {} => {
                let offers = self.blocking(|_| {
                    let can_elevate = ThisComputer.can_elevate();
                    desktop::PROGRAMS.iter().map(|p| p.offer(can_elevate)).collect::<Vec<AppOffer>>()
                });
                value(offers.await?)
            }
            Call::OpenDownloadPage { app } => {
                platform::open_path(Path::new(desktop::program(app).page));
                unit
            }
            Call::ServerConnect { login, trusted } => value(self.server_connect(login, trusted).await?),
            Call::ServerNewPassword { password } => value(self.server_new_password(password).await?),
            Call::ServerInstall {} => value(self.server_install().await?),
            Call::ServerCheck {} => value(self.server_check().await?),
            Call::ServerRemove { id, login, trusted } => value(self.server_remove(id, login, trusted).await?),
            Call::ServerForget { id } => {
                self.change(None, move |c| {
                    c.servers.retain(|s| s.id != id);
                    Ok(())
                })
                .await
            }
            Call::ServerCancel { undo } => value(self.server_cancel(undo).await?),
            Call::ServerRelease {} => {
                self.server_release().await;
                unit
            }
            Call::SessionEnding {} => {
                // the guard is asked over a pipe: not on a runtime worker
                let _ = tokio::task::spawn_blocking(super::guard::session_ending).await;
                unit
            }
            Call::UiError { msg } => {
                log_line(&format!("ошибка интерфейса: {msg}"));
                unit
            }
        }
    }
}
