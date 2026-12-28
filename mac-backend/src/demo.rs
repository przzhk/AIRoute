//! `--demo`: realistic fake state held in memory. Nothing here reads or writes the system, the disk or the network,
//! so only pure functions of airoute-core may be called (no `Config::load/update`, no `app_dir`, no `platform`).
//!
//! Magic inputs for the UI developer:
//! - server login host containing "changed" -> `keyChanged` (accepted when sent back as `trusted`);
//!   user "expired" -> `newPassword`; a key with an empty passphrase -> `keyLocked`; user "closed" -> error;
//! - server port 4444 in the login -> `portClosed` after install;
//! - `add_proxy` with an unparsable line -> a real parser error.
//!
//! The connection goes lost and comes back through `retry_link`; `release_frozen` releases the frozen apps.

use crate::options::{self, apply_option};
use crate::protocol::{value, Backend, Call, Leave, Outbox, VERSION};
use crate::view::{build_state, Facts};
use airoute_contract::*;
use airoute_core::config::{Config, ServerRecord};
use airoute_core::route;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

/// 1 x 1 PNG; real icons come from the installed apps.
const ICON: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkaPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

struct Held {
    host: String,
    port: u16,
    user: String,
    /// The id of the server being removed.
    remove: Option<String>,
}

struct Demo {
    config: Config,
    revision: u64,
    on_since: i64,
    link: LinkView,
    frozen: Vec<FrozenView>,
    released: bool,
    running: HashSet<AppId>,
    tools: ToolsView,
    events: VecDeque<LinkEvent>,
    reputation_key: String,
    reported: bool,
    held: Option<Held>,
    cancelled: HashSet<String>,
    traffic: u64,
}

pub struct DemoBackend {
    demo: Mutex<Demo>,
    out: Arc<Outbox>,
    clock: fn() -> i64,
    /// 100 = simulated delays as described; 0 = none (tests).
    pace: u32,
    ticking: AtomicBool,
    me: Weak<DemoBackend>,
}

pub fn system_clock() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn demo_config() -> Config {
    let mut c = Config { relay_port: 18765, system_pac: true, setup_done: true, ..Config::default() };
    for (raw, name) in [
        ("vless://00000000-0000-4000-8000-000000000000@nl.example.net:443?security=tls&type=tcp&sni=nl.example.net", "Амстердам"),
        ("socks5://demo:demo@fi.example.net:1080", "Рабочий"),
        ("http://203.0.113.80:8080", "Запасной"),
    ] {
        if let Ok((p, name)) = options::parse_new(raw, name) {
            let _ = options::add(&mut c, p, name);
        }
    }
    // fixed ids, so that the fixtures and the UI tests do not change from run to run
    for (i, e) in c.proxies.iter_mut().enumerate() {
        e.id = format!("p{}", i + 1);
    }
    c.active = "p1".into();
    c.presets.insert("cursor".into(), true);
    c.extra_domains = vec!["poe.com".into()];
    c.servers = vec![ServerRecord {
        id: "s1".into(),
        host: "nl.example.net".into(),
        port: 22,
        user: "root".into(),
        fingerprint: "SHA256:demo0demo0demo0demo0demo0demo0demo0demo0dem".into(),
        proxies: vec!["p1".into()],
    }];
    c
}

impl DemoBackend {
    pub fn new(out: Arc<Outbox>, clock: fn() -> i64, pace: u32) -> Arc<DemoBackend> {
        let now = clock();
        let event = |ago: i64, kind, text: &str| LinkEvent { ts: now - ago * 60_000, kind, text: text.into() };
        let events = [
            event(151, EventKind::Network, "Сменилась сеть, страна проверена"),
            event(5, EventKind::Frozen, "Прокси не ответил, Claude и ChatGPT заморожены"),
            event(4, EventKind::Back, "Связь с прокси восстановлена"),
        ];
        let tool = |installed, connected, running| ToolView { installed, connected, running };
        let demo = Demo {
            config: demo_config(),
            revision: 0,
            on_since: now - 37 * 60_000,
            link: LinkView { phase: LinkPhase::Online, since: now - 4 * 60_000, reason: String::new(), next_try_at: None, on_backup: false },
            frozen: vec![],
            released: false,
            running: [AppId::Claude, AppId::Cursor].into(),
            tools: ToolsView { claude_code: tool(true, true, true), codex_cli: tool(false, false, false) },
            events: events.into(),
            reputation_key: String::new(),
            reported: true,
            held: None,
            cancelled: HashSet::new(),
            traffic: 0,
        };
        Arc::new_cyclic(|me| DemoBackend { demo: Mutex::new(demo), out, clock, pace, ticking: AtomicBool::new(false), me: me.clone() })
    }

    fn lock(&self) -> MutexGuard<'_, Demo> {
        airoute_core::lock(&self.demo)
    }

    async fn wait(&self, ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms * u64::from(self.pace) / 100)).await;
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn state_of(&self, d: &mut Demo) -> State {
        d.revision += 1;
        let on = d.config.system_pac && !d.config.proxies.is_empty();
        if !on {
            d.link = LinkView { since: d.link.since, ..LinkView::default() };
            d.on_since = 0;
        } else {
            if d.link.phase == LinkPhase::Off {
                d.link = LinkView { phase: LinkPhase::Online, since: self.now(), ..LinkView::default() };
            }
            if d.on_since == 0 {
                d.on_since = self.now();
            }
        }
        let known = [(AppId::Claude, "Claude"), (AppId::ChatGpt, "ChatGPT"), (AppId::Antigravity, "Antigravity"), (AppId::Cursor, "Grok Build")];
        let facts = Facts {
            relay_alive: true,
            pac: d.config.system_pac,
            relay_error: String::new(),
            apply_errors: vec![],
            apps: known.iter().map(|&(id, name)| AppView { id, name: name.into(), running: d.running.contains(&id) }).collect(),
            antigravity_installed: true,
            autostart: d.config.autostart,
            revision: d.revision,
            country: if on { "NL".into() } else { String::new() },
            ip: if on { "203.0.113.7".into() } else { String::new() },
            link: d.link.clone(),
            frozen: d.frozen.clone(),
            released: d.released,
            tools: d.tools,
            stale: if on && d.running.contains(&AppId::Cursor) { vec![AppId::Cursor] } else { vec![] },
        };
        let since = d.on_since;
        build_state(&d.config, facts, |_| since)
    }

    fn publish(&self) -> State {
        let mut d = self.lock();
        let state = self.state_of(&mut d);
        self.out.event("state", &state);
        state
    }

    fn applied(&self, msgs: Vec<String>) -> Result<Value, String> {
        value(Applied { state: self.publish(), msgs, errors: vec![] })
    }

    fn change(&self, msg: Option<&str>, f: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<Value, String> {
        {
            let mut d = self.lock();
            let mut c = d.config.clone();
            f(&mut c)?;
            d.config = c;
        }
        self.applied(msg.into_iter().map(String::from).collect())
    }

    fn link_event(&self, kind: EventKind, text: &str) {
        let event = LinkEvent { ts: self.now(), kind, text: text.into() };
        let mut d = self.lock();
        d.events.push_back(event.clone());
        if d.events.len() > 50 {
            d.events.pop_front();
        }
        drop(d);
        self.out.event("link_event", &event);
    }

    fn set_link(&self, phase: LinkPhase, reason: &str) {
        let since = self.now();
        self.lock().link = LinkView { phase, since, reason: reason.into(), next_try_at: None, on_backup: false };
        self.publish();
    }

    fn latencies(&self) -> Vec<LatencyPoint> {
        let now = self.now();
        (0..60).map(|i| (now - (59 - i) * 5_000, (i != 41).then(|| 82 + (i * 37 % 23) as u64))).collect()
    }

    fn stats(&self) -> Stats {
        let grown = self.lock().traffic;
        let now = self.now();
        let host = |host: &str, up, down, conns, errors| HostStat { host: host.into(), up, down, conns, errors };
        let conn = |ago, host: &str, up, down, ms, error: Option<&str>| ConnLog {
            ts: now - ago,
            host: host.into(),
            via: "Амстердам".into(),
            up,
            down,
            ms,
            error: error.map(String::from),
        };
        Stats {
            active: 3,
            total_up: 13_000_000 + grown * 500,
            total_down: 185_000_000 + grown * 1600,
            hosts: vec![
                host("claude.ai", 2_100_000 + grown * 300, 33_000_000 + grown * 900, 41, 0),
                host("api.anthropic.com", 1_400_000, 18_000_000, 22, 0),
                host("chatgpt.com", 700_000 + grown * 200, 10_000_000 + grown * 700, 17, 1),
            ],
            log: vec![
                conn(3000, "claude.ai", 3200, 48_000, 82, None),
                conn(9000, "chatgpt.com", 900, 0, 10_000, Some("прокси не ответил")),
            ],
        }
    }

    fn checks(&self) -> Vec<CheckItem> {
        let item = |id: &str, name: &str, status, text: &str, ms| CheckItem { id: id.into(), name: name.into(), status, text: text.into(), ms };
        vec![
            item("conn", "Прокси отвечает", Status::Ok, "Соединение есть", Some(84)),
            item("country", "Страна выхода", Status::Ok, "NL", None),
            item("anthropic", "api.anthropic.com", Status::Warn, "Отвечает медленно", Some(940)),
            item("claude", "claude.ai", Status::Unknown, "без браузера не проверить", Some(240)),
        ]
    }

    fn reputation(&self) -> Reputation {
        let d = self.lock();
        let now = self.now();
        let key = &d.reputation_key;
        let key_tail = key.chars().skip(key.chars().count().saturating_sub(4)).collect();
        let source = |source, finding| SourceReport { source, at: now - 60_000, asked: now - 60_000, finding, retry: None, list_date: None };
        let report = d.reported.then(|| Report {
            ip: "203.0.113.7".into(),
            sources: vec![
                source(
                    RepSource::Proxycheck,
                    Finding::Network(Network {
                        kind: Some(NetKind::Hosting),
                        provider: "Example Hosting".into(),
                        asn: "AS64500".into(),
                        country: "NL".into(),
                        hosting: true,
                        attacks: vec![("login_attempt".into(), 2)],
                        ..Network::default()
                    }),
                ),
                source(RepSource::StopForumSpam, Finding::Forum { times: 3, last: now - 40 * 86_400_000, fresh: false, tor: false }),
                source(RepSource::DroneBl, Finding::Clear),
                source(RepSource::SpamCop, Finding::Listed(2)),
                SourceReport { retry: Some(Gap::Http(503)), ..source(RepSource::Drop, Finding::NoData(Gap::Timeout)) },
            ],
            ai: Some(AiReport { at: now - 60_000, items: self.checks().into_iter().skip(2).collect() }),
            again_at: now + 3_600_000,
        });
        Reputation { report, key_tail }
    }

    async fn install(&self, tool: Installable) -> Result<Value, String> {
        if !self.lock().config.system_pac {
            return Err("Сначала включите AIRoute: скачивается только через ваш прокси.".into());
        }
        let name = serde_json::to_string(&tool).unwrap_or_default();
        self.lock().cancelled.remove(&name);
        let steps = [
            (Stage::Prepare, None),
            (Stage::Download, Some(0)),
            (Stage::Download, Some(35)),
            (Stage::Download, Some(72)),
            (Stage::Download, Some(100)),
            (Stage::Install, None),
            (Stage::Connect, None),
        ];
        for (stage, percent) in steps {
            if self.lock().cancelled.contains(&name) {
                return Err("Установка отменена.".into());
            }
            self.out.event("install", InstallProgress { target: tool, stage, percent });
            self.wait(700).await;
        }
        let installed = ToolView { installed: true, connected: true, running: false };
        match tool {
            Installable::Tool(Tool::ClaudeCode) => self.lock().tools.claude_code = installed,
            Installable::Tool(Tool::CodexCli) => self.lock().tools.codex_cli = installed,
            Installable::App(_) => {}
        }
        self.publish();
        Ok(Value::Null)
    }

    async fn steps(&self, steps: &[ServerStep]) {
        for &step in steps {
            let percents: &[Option<u8>] = if step == ServerStep::Download { &[Some(0), Some(50), Some(100)] } else { &[None] };
            for &percent in percents {
                self.out.event("server", ServerProgress { step, percent });
                self.wait(600).await;
            }
        }
    }

    async fn log_in(&self, login: ServerLogin, trusted: Option<String>, remove: Option<String>) -> Result<Value, String> {
        self.steps(&[ServerStep::Connect]).await;
        if login.user == "closed" {
            return Err("Сервер не принял логин или пароль.".into());
        }
        if login.host.contains("changed") && trusted.as_deref() != Some("SHA256:demo-new-key") {
            return value(ServerReply::KeyChanged { fingerprint: "SHA256:demo-new-key".into() });
        }
        if matches!(&login.auth, ServerAuth::Key { passphrase, .. } if passphrase.is_empty()) {
            return value(ServerReply::KeyLocked);
        }
        let expired = login.user == "expired";
        self.lock().held = Some(Held { host: login.host, port: login.port, user: login.user, remove });
        if expired {
            return value(ServerReply::NewPassword);
        }
        self.entered().await
    }

    async fn entered(&self) -> Result<Value, String> {
        let remove = self.lock().held.as_ref().and_then(|h| h.remove.clone());
        if let Some(id) = remove {
            self.steps(&[ServerStep::Remove]).await;
            let applied = self.change(Some("Прокси убран с сервера и из списка."), |c| {
                if let Some(record) = c.servers.iter().find(|s| s.id == id) {
                    for proxy in c.server_proxies(record) {
                        options::forget_proxy(c, &proxy);
                    }
                }
                c.servers.retain(|s| s.id != id);
                Ok(())
            })?;
            self.lock().held = None;
            let applied: Applied = serde_json::from_value(applied).map_err(|e| e.to_string())?;
            return value(ServerReply::Removed(Box::new(applied)));
        }
        self.steps(&[ServerStep::Inspect]).await;
        value(ServerReply::Ready(ServerPlan {
            fingerprint: "SHA256:demo1demo1demo1demo1demo1demo1demo1demo1dem".into(),
            system: "Ubuntu 26.04".into(),
            country: "NL".into(),
            port: 443,
            installed: false,
            notes: vec!["Порт 443 свободен.".into()],
        }))
    }

    async fn finish_server(&self) -> Result<Value, String> {
        let Some((host, port, user)) = self.lock().held.as_ref().map(|h| (h.host.clone(), h.port, h.user.clone())) else {
            return Err(SERVER_CLOSED.into());
        };
        if port == 4444 {
            return value(ServerDone::PortClosed { port: 443 });
        }
        let link = format!("vless://00000000-0000-4000-8000-000000000001@{host}:443?security=tls&type=tcp&sni={host}");
        let (proxy, _) = options::parse_new(&link, "")?;
        let record = ServerRecord { host, port, user, fingerprint: "SHA256:demo1".into(), ..ServerRecord::default() };
        let applied = self.change(Some("Сервер настроен, прокси добавлен в список."), |c| {
            c.adopt_server(record, vec![(proxy, true)]);
            Ok(())
        })?;
        self.lock().held = None;
        let applied: Applied = serde_json::from_value(applied).map_err(|e| e.to_string())?;
        value(ServerDone::Works(Box::new(applied)))
    }

    fn start_ticking(self: Arc<Self>) {
        if self.pace == 0 || self.ticking.swap(true, Ordering::SeqCst) {
            return;
        }
        tokio::spawn(async move {
            let mut tick = 0u64;
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                tick += 1;
                let online = self.lock().link.phase == LinkPhase::Online;
                if online && tick % 2 == 0 {
                    self.lock().traffic += 97;
                    self.out.event("stats", self.stats());
                }
                if online && tick % 5 == 0 {
                    let point: LatencyPoint = (self.now(), Some(80 + tick * 7 % 31));
                    self.out.event("latency", point);
                }
            }
        });
    }

    async fn handle(&self, call: Call) -> Result<Value, String> {
        let unit = Ok(Value::Null);
        match call {
            Call::Hello { .. } | Call::Shutdown { .. } => Err("handled by the protocol".into()),
            Call::GetState {} => {
                let mut d = self.lock();
                value(self.state_of(&mut d))
            }
            Call::ParseProxyCmd { raw } => value(ParsedProxy { display: airoute_core::proxy::parse_proxy(&raw)?.display() }),
            Call::AddProxy { raw, name } => {
                let (p, name) = options::parse_new(&raw, &name)?;
                self.change(None, |c| options::add(c, p, name))
            }
            Call::UpdateProxy { id, raw, name } => {
                let parsed = if raw.trim().is_empty() { None } else { Some(airoute_core::proxy::parse_proxy(&raw)?) };
                self.change(None, |c| options::update(c, &id, parsed, &name))
            }
            Call::RemoveProxy { id } => self.change(Some("Прокси удалён."), |c| {
                options::forget_proxy(c, &id);
                Ok(())
            }),
            Call::SetActive { id } => self.change(None, |c| options::choose(c, &id)),
            Call::MoveProxy { id, up } => self.change(None, |c| {
                options::move_proxy(c, &id, up);
                Ok(())
            }),
            Call::PingProxy { id } => {
                if !self.lock().config.proxies.iter().any(|e| e.id == id) {
                    return Err("прокси не найден".into());
                }
                self.wait(300).await;
                value(84u64)
            }
            Call::SetOption { name, value: v } => {
                let option = name.parse::<OptionName>()?;
                self.change(None, |c| apply_option(c, &option, &v, |c| c.system_pac))
            }
            Call::SetExtraDomains { text } => {
                let (list, bad) = options::split_extra_domains(&text);
                let msg = (!bad.is_empty()).then(|| format!("Пропустил, не похоже на адрес: {}", bad.join(", ")));
                self.change(msg.as_deref(), |c| {
                    c.extra_domains = list;
                    Ok(())
                })
            }
            Call::TurnOff {} => self.change(None, |c| {
                options::turn_everything_off(c);
                Ok(())
            }),
            Call::RouteOf { address } => value(route::route_of(&self.lock().config, &address)?),
            // demo never touches files: the path is ignored
            Call::ExportSettings { with_passwords, .. } => value(options::export_message(with_passwords)),
            Call::ImportSettings { .. } => self.applied(vec!["Настройки загружены.".into()]),
            Call::OpenLog {} | Call::OpenDir {} | Call::OpenReputationPage { .. } | Call::OpenDownloadPage { .. } => unit,
            Call::RunChecks {} => {
                self.wait(1500).await;
                value(self.checks())
            }
            Call::RunSpeed {} => {
                self.wait(2000).await;
                value(48.6)
            }
            Call::GetStats {} => value(self.stats()),
            Call::ResetStats {} => {
                self.lock().traffic = 0;
                unit
            }
            Call::GetLatency {} => value(self.latencies()),
            Call::GetEvents {} => value(self.lock().events.iter().rev().cloned().collect::<Vec<_>>()),
            Call::RetryLink {} => {
                if !self.lock().config.system_pac {
                    return unit;
                }
                // first press loses the connection, the next one brings it back: both looks can be seen
                if self.lock().link.phase == LinkPhase::Online {
                    {
                        let mut d = self.lock();
                        d.frozen = vec![FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 6 }];
                        d.released = false;
                    }
                    self.set_link(LinkPhase::Reconnecting, "Прокси не отвечает");
                    self.link_event(EventKind::Lost, "Связь с прокси пропала");
                    self.link_event(EventKind::Frozen, "Claude заморожен до восстановления связи");
                    self.out.event("notify", json!({ "title": "AIRoute: прокси не отвечает", "body": "Claude заморожен до восстановления связи." }));
                } else {
                    self.lock().frozen.clear();
                    self.set_link(LinkPhase::Online, "");
                    self.link_event(EventKind::Back, "Связь с прокси восстановлена");
                    self.link_event(EventKind::Thawed, "Claude снова работает");
                }
                unit
            }
            Call::ReleaseFrozen {} => {
                {
                    let mut d = self.lock();
                    d.released = !d.frozen.is_empty();
                    d.frozen.clear();
                }
                self.applied(vec![])
            }
            Call::GetReputation {} => value(self.reputation()),
            Call::CheckReputation {} => {
                if self.lock().config.proxies.is_empty() {
                    return Err("Сначала добавьте прокси.".into());
                }
                self.wait(1500).await;
                self.lock().reported = true;
                value(self.reputation())
            }
            Call::SetReputationKey { key } => {
                let key = airoute_core::reputation::clean_key(&key)?;
                self.lock().reputation_key = key;
                value(self.reputation())
            }
            Call::RestartApp { id } => {
                self.lock().running.insert(id);
                self.publish();
                value("Перезапущено.")
            }
            Call::LaunchApp { id } => {
                self.lock().running.insert(id);
                self.publish();
                value("Запущено.")
            }
            Call::CloseApps { ids } => {
                self.lock().running.retain(|id| !ids.contains(id));
                self.publish();
                unit
            }
            Call::GetAppIcons { .. } => value([AppId::Claude, AppId::ChatGpt].map(|a| (a.as_str(), ICON)).into_iter().collect::<BTreeMap<_, _>>()),
            Call::GetInstalledApps {} => value(json!({ "claude": true, "chatgpt": true, "antigravity": false, "cursor": true })),
            Call::CheckPrograms {} => unit,
            Call::SessionEnding {} => unit,
            Call::ServerRelease {} => {
                self.lock().held = None;
                unit
            }
            Call::InstallTool { tool } => self.install(tool).await,
            Call::CancelInstall { tool } => {
                let name = serde_json::to_string(&tool).unwrap_or_default();
                self.lock().cancelled.insert(name);
                unit
            }
            Call::AppOffers {} => value(vec![
                AppOffer { id: AppId::Claude, size_mb: 210, way: Way::Direct, store: false },
                AppOffer { id: AppId::ChatGpt, size_mb: 340, way: Way::AsksWindows, store: false },
                AppOffer { id: AppId::Antigravity, size_mb: 180, way: Way::Page, store: false },
            ]),
            Call::ServerConnect { login, trusted } => self.log_in(login, trusted, None).await,
            Call::ServerRemove { id, login, trusted } => {
                if !self.lock().config.servers.iter().any(|s| s.id == id) {
                    return Err("Этот сервер уже убран из списка.".into());
                }
                self.log_in(login, trusted, Some(id)).await
            }
            Call::ServerNewPassword { .. } => {
                if self.lock().held.is_none() {
                    return Err(SERVER_CLOSED.into());
                }
                self.entered().await
            }
            Call::ServerInstall {} => {
                self.steps(&[ServerStep::Download, ServerStep::Install, ServerStep::Check]).await;
                self.finish_server().await
            }
            Call::ServerCheck {} => {
                self.steps(&[ServerStep::Check]).await;
                self.finish_server().await
            }
            Call::ServerForget { id } => self.change(None, |c| {
                c.servers.retain(|s| s.id != id);
                Ok(())
            }),
            Call::ServerCancel { .. } => {
                self.lock().held = None;
                unit
            }
            Call::UiError { msg } => {
                eprintln!("UI error: {msg}");
                unit
            }
        }
    }
}

impl Backend for DemoBackend {
    fn demo(&self) -> bool {
        true
    }

    async fn call(self: Arc<Self>, call: Call) -> Result<Value, String> {
        self.handle(call).await
    }

    fn greeted(&self) {
        // the state may have changed between the hello response and now
        self.publish();
        if let Some(me) = self.me.upgrade() {
            me.start_ticking();
        }
    }

    async fn shutdown(self: Arc<Self>, _why: Leave) -> Vec<String> {
        eprintln!("demo backend {VERSION}: stopped");
        vec![]
    }
}
