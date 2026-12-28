//! Системный PAC через networksetup (WP1). Здесь только запуск программы; всё остальное — в `pac_logic.rs`.

#[path = "pac_logic.rs"]
mod logic;

use crate::lock;
use crate::owned::{Ledger, Store};
use logic::{Announced, Net, NetStore, Proxy, Service};
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// networksetup может ждать окна с паролем: дольше не ждём.
const TIMEOUT: Duration = Duration::from_secs(20);

fn networksetup(args: &[String]) -> Result<String, String> {
    let cannot = |e: std::io::Error| format!("не удалось запустить networksetup: {e}");
    let mut child = Command::new("/usr/sbin/networksetup")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(cannot)? {
            break status;
        }
        if began.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("networksetup не ответил: возможно, macOS ждёт пароль администратора".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // ответы короткие и помещаются в буфер канала
    let (mut out, mut err) = (String::new(), String::new());
    if let Some(mut pipe) = child.stdout.take() {
        let _ = pipe.read_to_string(&mut out);
    }
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut err);
    }
    match logic::failure(status.success(), &out, &err) {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

struct Networksetup;

impl Net for Networksetup {
    fn services(&self) -> Result<Vec<Service>, String> {
        networksetup(&logic::list_args()).map(|out| logic::parse_services(&out))
    }
    fn query(&self, service: &str) -> Result<Proxy, String> {
        logic::parse_autoproxy(&networksetup(&logic::get_args(service))?)
    }
    fn set(&self, service: &str, p: &Proxy) -> Result<(), String> {
        logic::set_args(service, p).iter().try_for_each(|args| networksetup(args).map(drop))
    }
}

/// Учёт настроек прокси. Пространство "macos", ключи `pac:<сетевая служба>`, значение — канонический JSON
/// `{"enabled":bool,"url":string}`. Выключенная служба с нашим адресом читается как пустое значение:
/// вернуть адрес к «(null)» networksetup не умеет.
pub struct PacStore;

impl Store for PacStore {
    fn ns(&self) -> String {
        logic::NS.into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        NetStore(&Networksetup).get(key)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        forget_cached();
        NetStore(&Networksetup).set(key, v)
    }
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        logic::owns(cur, applied)
    }
}

static ANNOUNCED: Mutex<Option<Announced>> = Mutex::new(None);

/// Состояние спрашивают часто, а каждый опрос — запуски networksetup: ответ живёт пару секунд
/// или до извещения о переменах.
static SEEN: Mutex<Option<(Instant, u16, (bool, bool))>> = Mutex::new(None);

pub(super) fn forget_cached() {
    *lock(&SEEN) = None;
}

fn coverage(port: u16) -> (bool, bool) {
    let mut seen = lock(&SEEN);
    match *seen {
        Some((at, p, answer)) if p == port && at.elapsed() < Duration::from_secs(2) => answer,
        _ => {
            let answer = logic::coverage(&Networksetup, port);
            *seen = Some((Instant::now(), port, answer));
            answer
        }
    }
}

pub fn set_system_pac(on: bool, port: u16, body: &str) -> Result<(), String> {
    let mut announced = lock(&ANNOUNCED);
    let now = chrono::Utc::now().timestamp_millis();
    let result = logic::set_pac(&Networksetup, &Ledger::standard(), on, port, body, &mut announced, now);
    forget_cached();
    result
}

/// Только при включённом прокси. До первого включения в этом запуске адреса ещё нет — и делать нечего.
pub fn pac_pick_up(port: u16) -> Result<bool, String> {
    let announced = lock(&ANNOUNCED);
    let Some(version) = announced.as_ref().map(|a| a.version) else { return Ok(false) };
    let result = logic::pick_up(&Networksetup, &Ledger::standard(), port, version);
    forget_cached();
    result
}

pub fn pac_active(port: u16) -> bool {
    coverage(port).0
}

fn effective() -> Option<Proxy> {
    let out = Command::new("/usr/sbin/scutil").arg("--proxy").stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| logic::effective_pac(&String::from_utf8_lossy(&out.stdout)))
}

/// Наш PAC стоит у служб, но программы получают другие настройки: так делает VPN. Не удалось узнать — не жалуемся.
pub fn pac_overridden(port: u16) -> bool {
    if !coverage(port).1 {
        return false;
    }
    let differs = || effective().is_some_and(|seen| logic::overridden(true, &seen, port));
    // только что поставленное доходит не мгновенно
    differs() && {
        std::thread::sleep(Duration::from_millis(400));
        differs()
    }
}

pub fn pac_announced(port: u16) -> bool {
    coverage(port).1
}

pub fn pac_leftover(port: u16) -> bool {
    Ledger::standard().keys(&PacStore).is_ok_and(|keys| keys.is_empty()) && pac_announced(port)
}

pub fn pac_displaced() -> bool {
    logic::displaced(&Networksetup, &Ledger::standard())
}
