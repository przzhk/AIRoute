//! Команды программы: ответы, задержки и тексты ошибок.

use super::js::{get, object, set, to_js};
use super::{bus, data, now, param, reputation, rules, server, state, wait};
use airoute_contract::{
    AppId, AppOffer, AppView, InstallProgress, Installable, LatencyPoint, LinkPhase, OptionName, Release, Stage, State, Stats, Tool, ToolView,
    UpdateInfo, UpdateProgress, Way,
};
use js_sys::Object;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::future::Future;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

type Answer = Result<JsValue, JsValue>;

thread_local! {
    /// Что установлено: ответ get_installed_apps.
    static INSTALLED: RefCell<Object> = RefCell::default();
    /// Открытые программы. Живут отдельно от состояния: «закрытые» перед выключением возвращаются со следующим запуском.
    static RUNNING: RefCell<HashSet<AppId>> = RefCell::default();
    static CANCELLED: RefCell<HashSet<Installable>> = RefCell::default();
    /// Установщики идут по одному, как в программе.
    static INSTALLER_BUSY: Cell<bool> = const { Cell::new(false) };
    /// Номер последнего включения или выключения: запоздавшая связь после выключения не нужна.
    static TURN: Cell<u32> = const { Cell::new(0) };
}

pub fn init(installed: Object, running: Vec<AppId>) {
    INSTALLED.set(installed);
    RUNNING.set(running.into_iter().collect());
}

/// Включение, как в программе: сначала «запускается», потом связь. Состояние меняется сразу, при вызове.
fn power(on: bool) -> Result<impl Future<Output = Result<(), JsValue>>, JsValue> {
    let mine = TURN.get() + 1;
    TURN.set(mine);
    state::set_phase(if on { LinkPhase::Starting } else { LinkPhase::Off })?;
    Ok(async move {
        if on {
            wait(900).await;
            if mine == TURN.get() {
                state::set_phase(LinkPhase::Online)?;
            }
        }
        Ok(())
    })
}

pub fn toggle_power() -> Result<impl Future<Output = Result<(), JsValue>>, JsValue> {
    power(!state::read()?.on)
}

/// Продолжение, которого команда не ждёт.
fn detach(task: impl Future<Output = Result<(), JsValue>> + 'static) {
    spawn_local(async move {
        if let Err(e) = task.await {
            leptos::logging::error!("демо: {e:?}");
        }
    });
}

/// Ответ команды, которая меняет настройки.
fn applied(patch: &Object, msgs: &[String]) -> JsValue {
    object([("state", state::next(patch)), ("msgs", to_js(&msgs)), ("errors", js_sys::Array::new().into())]).into()
}

/// Копия объекта с одним заменённым полем.
fn with_field(source: &JsValue, name: &str, value: JsValue) -> JsValue {
    let copy = Object::assign(&Object::new(), &Object::from(source.clone()));
    set(&copy, name, &value);
    copy.into()
}

fn set_option(name: &str, value: JsValue) -> Answer {
    let current = state::current();
    let patch = match name.parse() {
        Ok(OptionName::TogglePower) => {
            let on = match value.as_bool() {
                Some(on) => on,
                None => !state::read()?.on,
            };
            detach(power(on)?);
            object([])
        }
        Ok(OptionName::Protect | OptionName::Freeze) => {
            state::next(&object([("guard", with_field(&get(&current, "guard"), name, value))]));
            // от настроек защиты зависит, что сейчас заморожено
            state::phase_patch(state::read()?.link.phase)?
        }
        Ok(OptionName::Group(id)) => object([("groupsOn", with_field(&get(&current, "groupsOn"), &id, value.is_truthy().into()))]),
        Ok(OptionName::Preset(id)) => object([("presetsOn", with_field(&get(&current, "presetsOn"), &id, value.is_truthy().into()))]),
        _ => object([(name, value)]),
    };
    Ok(applied(&patch, &[]))
}

/// Без связи замеры кончаются там, где она пропала; при обрыве дальше идут неудачные.
fn latency() -> Result<Vec<LatencyPoint>, JsValue> {
    let link = state::read()?.link;
    let all = data::latency(now());
    if link.phase == LinkPhase::Online {
        return Ok(all);
    }
    let lost = matches!(link.phase, LinkPhase::Reconnecting | LinkPhase::Offline);
    Ok(all.into_iter().filter_map(|(ts, ms)| if ts < link.since { Some((ts, ms)) } else { lost.then_some((ts, None)) }).collect())
}

fn route_of(address: &str) -> Answer {
    let state = state::read()?;
    let (host, group, route) = rules::route_of(&state, address).ok_or("Это не похоже на адрес сайта")?;
    Ok(object([("host", host.into()), ("group", to_js(&group)), ("route", to_js(&route))]).into())
}

fn parse_proxy(raw: &str) -> Answer {
    let display = rules::proxy_parsed(raw).ok_or("Не получается разобрать адрес прокси")?;
    Ok(object([("display", display.into())]).into())
}

fn edit_proxies(edit: impl FnOnce(&mut State)) -> Answer {
    let mut state = state::read()?;
    edit(&mut state);
    Ok(applied(&object([("active", to_js(&state.active)), ("home", to_js(&state.home)), ("link", to_js(&state.link)), ("proxies", to_js(&state.proxies))]), &[]))
}

fn set_extra_domains(text: &str) -> Answer {
    let (good, bad) = rules::split_domains(text);
    let msgs = (!bad.is_empty()).then(|| format!("Пропустил, не похоже на адрес: {}", bad.join(", ")));
    Ok(applied(&object([("extraDomains", good.join("\n").into())]), msgs.as_slice()))
}

fn retry_link() -> Result<(), JsValue> {
    state::set_phase(LinkPhase::Checking)?;
    detach(async {
        wait(1200).await;
        state::set_phase(LinkPhase::Online)
    });
    Ok(())
}

/// Поменять, какие программы открыты; номер состояния растёт только при запуске.
fn apps_running(running: impl Fn(&AppView) -> bool) -> Result<Object, JsValue> {
    let mut apps = state::read()?.apps;
    apps.iter_mut().for_each(|app| app.running = running(app));
    Ok(object([("apps", to_js(&apps))]))
}

fn close_apps(ids: JsValue) -> Result<(), JsValue> {
    let ids: Vec<AppId> = serde_wasm_bindgen::from_value(ids)?;
    state::replace(&apps_running(|app| app.running && !ids.contains(&app.id))?);
    state::send();
    Ok(())
}

fn release_frozen() -> Answer {
    let mut guard = state::read()?.guard;
    guard.released = true;
    guard.frozen.clear();
    Ok(applied(&object([("guard", to_js(&guard))]), &[]))
}

async fn restart_app(id: JsValue) -> Answer {
    let id: AppId = serde_wasm_bindgen::from_value(id)?;
    wait(800).await;
    Ok(format!("{} перезапущен.", app_name(id)?).into())
}

async fn launch_app(id: JsValue) -> Answer {
    let id: AppId = serde_wasm_bindgen::from_value(id)?;
    wait(800).await;
    RUNNING.with_borrow_mut(|running| running.insert(id));
    state::next(&apps_running(|app| RUNNING.with_borrow(|running| running.contains(&app.id)))?);
    state::send();
    Ok(format!("{} запущен.", app_name(id)?).into())
}

fn app_name(id: AppId) -> Result<String, JsValue> {
    Ok(state::read()?.apps.into_iter().find(|app| app.id == id).map(|app| app.name).unwrap_or_default())
}

fn app_offers() -> Vec<AppOffer> {
    // standard=1 — учётная запись без прав администратора
    let package = if param("standard").is_some() { Way::Page } else { Way::AsksWindows };
    [(AppId::Claude, 320, package, false), (AppId::ChatGpt, 860, package, true), (AppId::Antigravity, 200, Way::Direct, false), (AppId::Cursor, 180, Way::Direct, false)]
        .map(|(id, size_mb, way, store)| AppOffer { id, size_mb, way, store })
        .into()
}

async fn install_stage(target: Installable, stage: Stage, percent: Option<u8>, ms: u64) -> Result<(), JsValue> {
    if CANCELLED.with_borrow(|cancelled| cancelled.contains(&target)) {
        return Err("Установка отменена".into());
    }
    bus::emit("install", &to_js(&InstallProgress { target, stage, percent }));
    wait(ms).await;
    Ok(())
}

async fn install_tool(target: JsValue) -> Answer {
    let target: Installable = serde_wasm_bindgen::from_value(target)?;
    CANCELLED.with_borrow_mut(|cancelled| cancelled.remove(&target));
    install_stage(target, Stage::Prepare, None, 700).await?;
    if param("fail").is_some() {
        return Err("Не удалось скачать: сервер не ответил. Проверьте интернет и прокси и попробуйте ещё раз.".into());
    }
    for percent in (0..=100).step_by(10) {
        install_stage(target, Stage::Download, Some(percent), 180).await?;
    }
    while INSTALLER_BUSY.get() {
        install_stage(target, Stage::Wait, None, 200).await?;
    }
    INSTALLER_BUSY.set(true);
    bus::emit("install", &to_js(&InstallProgress { target, stage: Stage::Install, percent: None }));
    wait(2500).await;
    INSTALLER_BUSY.set(false);
    install_stage(target, Stage::Connect, None, 500).await?;
    match target {
        Installable::Tool(tool) => {
            let state = state::read()?;
            let mut tools = state.tools;
            let installed = ToolView { installed: true, connected: state.on, running: false };
            match tool {
                Tool::ClaudeCode => tools.claude_code = installed,
                Tool::CodexCli => tools.codex_cli = installed,
            }
            state::next(&object([("tools", to_js(&tools))]));
        }
        Installable::App(app) => {
            INSTALLED.with_borrow(|installed| set(installed, app.as_str(), &true.into()));
            set_option(&app.route().to_string(), true.into())?;
        }
    }
    state::send();
    Ok(JsValue::UNDEFINED)
}

fn cancel_install(target: JsValue) -> Result<(), JsValue> {
    let target: Installable = serde_wasm_bindgen::from_value(target)?;
    CANCELLED.with_borrow_mut(|cancelled| cancelled.insert(target));
    Ok(())
}

async fn check_update() -> Answer {
    wait(700).await;
    if param("updatefail").as_deref() == Some("check") {
        return Err("Не получилось связаться с GitHub. Проверьте интернет и прокси.".into());
    }
    state::next(&object([("lastUpdateCheck", to_js(&now()))]));
    state::send();
    let release = param("update").filter(|v| !v.is_empty()).map(release);
    Ok(to_js(&UpdateInfo { available: release.is_some(), release }))
}

/// Обновление, которое «находит» демо.
pub fn release(version: String) -> Release {
    Release { version, notes: Some(data::NOTES.into()) }
}

async fn install_update() -> Answer {
    for percent in (0..=100).step_by(5) {
        // nosize=1: сервер не назвал размер; updatefail=install: обрыв на середине
        let shown = param("nosize").is_none().then_some(percent);
        bus::emit("update_progress", &to_js(&UpdateProgress { percent: shown }));
        wait(120).await;
        if percent == 40 && param("updatefail").as_deref() == Some("install") {
            return Err("Соединение оборвалось во время загрузки.".into());
        }
    }
    Ok(JsValue::UNDEFINED)
}

/// Выполнить команду. Остальное (окно, диалоги, журнал ошибок) молча ничего не делает.
pub async fn invoke(cmd: &str, args: JsValue) -> Answer {
    let arg = |name| get(&args, name);
    let text = |name| get(&args, name).as_string().unwrap_or_default();
    let done = JsValue::UNDEFINED;
    Ok(match cmd {
        "get_state" => state::current(),
        "set_option" => set_option(&text("name"), arg("value"))?,
        "get_latency" => to_js(&latency()?),
        "get_events" => to_js(&data::events(now())),
        "get_stats" => to_js(&if param("notraffic").is_some() { Stats::default() } else { data::stats(now()) }),
        // настоящих значков в обычном браузере нет; скрипт снимков может подложить свои в window.__icons
        "get_app_icons" => {
            let icons = get(&js_sys::global(), "__icons");
            if icons.is_null() || icons.is_undefined() { object([]).into() } else { icons }
        }
        "get_installed_apps" => INSTALLED.with_borrow(|installed| installed.clone().into()),
        "route_of" => route_of(&text("address"))?,
        "run_checks" => {
            wait(900).await;
            to_js(&data::checks(param("checks").as_deref()))
        }
        "get_reputation" => to_js(&reputation::get()),
        "check_reputation" => {
            wait(1500).await;
            to_js(&reputation::check())
        }
        "set_reputation_key" => to_js(&reputation::set_key(&text("key"))),
        "run_speed" => {
            wait(1500).await;
            48.3.into()
        }
        "ping_proxy" => {
            wait(300).await;
            // у каждого прокси своя задержка; четвёртый не отвечает, если это не только что настроенный сервер
            let id = text("id");
            match id.trim_start_matches('p').parse::<u32>().unwrap_or(1) {
                4 if !state::read()?.servers.iter().any(|server| server.proxies.contains(&id)) => {
                    return Err("Прокси не ответил вовремя".into())
                }
                n => (84 + (n - 1) * 34).into(),
            }
        }
        "parse_proxy_cmd" => parse_proxy(&text("raw"))?,
        "add_proxy" => edit_proxies(|s| rules::add_proxy(s, &text("raw"), &text("name")))?,
        "update_proxy" => edit_proxies(|s| rules::update_proxy(s, &text("id"), &text("name")))?,
        "remove_proxy" => edit_proxies(|s| rules::remove_proxy(s, &text("id")))?,
        "set_active" => edit_proxies(|s| rules::set_active(s, &text("id")))?,
        "move_proxy" => edit_proxies(|s| rules::move_proxy(s, &text("id"), arg("up").is_truthy()))?,
        "set_extra_domains" => set_extra_domains(&text("text"))?,
        "turn_off" => {
            detach(power(false)?);
            applied(&object([]), &[])
        }
        "retry_link" => retry_link().map(|()| done)?,
        "close_apps" => close_apps(arg("ids")).map(|()| done)?,
        "release_frozen" => release_frozen()?,
        "app_offers" => to_js(&app_offers()),
        "install_tool" => install_tool(arg("tool")).await?,
        "cancel_install" => cancel_install(arg("tool")).map(|()| done)?,
        "check_update" => check_update().await?,
        "install_update" => install_update().await?,
        "restart_app" => restart_app(arg("id")).await?,
        "launch_app" => launch_app(arg("id")).await?,
        "export_settings" => "Настройки сохранены".into(),
        "import_settings" => applied(&object([]), &["Настройки загружены".into()]),
        "plugin:dialog|open" if param("keyfile").is_some() => r"C:\Users\me\.ssh\id_ed25519".into(),
        c if c.starts_with("server_") => server::invoke(c, &args).await?,
        _ => done,
    })
}
