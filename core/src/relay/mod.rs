//! Локальный релей: HTTP-прокси на 127.0.0.1 без пароля, который передаёт
//! соединения вышестоящему прокси с логином и паролем и отдаёт /proxy.pac.

mod gate;
mod guard;
mod local;
mod server;
mod streams;
mod upstream;

pub use gate::{Gate, GateState, Report, HOLD};
pub use guard::stand_in;
pub use local::{guard_serves, relay_alive, request_quit};
pub(crate) use upstream::tls;
pub use upstream::{open_tunnel, Stream, RELAY_UA};

use crate::config::{config_path, Config, ProxyEntry};
use crate::lock;
use crate::proxy::Kind;
use crate::route::Rules;
use crate::singbox::{LogFn, Ports};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::net::TcpListener;
use upstream::TunnelError;

pub type Callback = LogFn;

/// Сколько ждать активный прокси и сколько — каждый запасной.
const PRIMARY_WAIT: Duration = Duration::from_secs(20);
const BACKUP_WAIT: Duration = Duration::from_secs(12);

/// Настройки и построенные по ним правила адресов: правила строятся раз на чтение файла, а не на каждое соединение.
#[derive(Clone)]
struct Loaded {
    cfg: Arc<Config>,
    rules: Arc<Rules>,
}

impl Loaded {
    fn new(cfg: Config) -> Loaded {
        Loaded { rules: Arc::new(Rules::new(&cfg)), cfg: Arc::new(cfg) }
    }
}

#[derive(Default)]
struct Cached {
    loaded: Option<Loaded>,
    mtime: Option<SystemTime>,
}

#[derive(Clone)]
pub struct Relay {
    cache: Arc<Mutex<Cached>>,
    config_path: Arc<PathBuf>,
    pub port: u16,
    log: Callback,
    /// Вызывается с id прокси, когда релей сам переключился на запасной.
    pub on_switch: Option<Callback>,
    /// Завершение проходит через владельца релея, чтобы вернуть настройки Windows.
    pub on_quit: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Отдавать только PAC, а соединения не открывать: так работает сторож.
    pac_only: bool,
    pub stats: Arc<crate::stats::Stats>,
    /// Локальные порты sing-box для прокси vless: id -> порт.
    pub vless_ports: Ports,
    /// Пускать ли соединения с сервисами ИИ. Без связи заслонка всегда открыта.
    pub gate: Arc<Gate>,
}

impl Relay {
    pub fn new(port: u16, log: Callback) -> Self {
        Relay {
            cache: Default::default(),
            config_path: Arc::new(config_path()),
            port,
            log,
            on_switch: None,
            on_quit: None,
            pac_only: false,
            stats: Default::default(),
            vless_ports: Default::default(),
            gate: Default::default(),
        }
    }

    /// Открывает туннель до target через активный прокси, а при сбое — через запасные.
    pub async fn tunnel(&self, target: &str) -> Result<(Box<dyn Stream>, ProxyEntry), String> {
        self.dial(target).await.map_err(|e| e.to_string())
    }

    /// То же, но с видом ошибки: от него зависит код ответа клиенту.
    async fn dial(&self, target: &str) -> Result<(Box<dyn Stream>, ProxyEntry), TunnelError> {
        let cfg = self.config();
        let order = cfg.upstream_order();
        let mut last = TunnelError::from("Прокси ещё не сохранён");
        for (i, e) in order.iter().enumerate() {
            let wait = if i == 0 { PRIMARY_WAIT } else { BACKUP_WAIT };
            let started = Instant::now();
            if e.proxy.kind() == Kind::Vless {
                self.vless_started(&e.id, wait).await;
            }
            match upstream::open(&e.proxy, &self.vless_ports, &e.id, target, wait.saturating_sub(started.elapsed())).await {
                Ok(s) => {
                    if i > 0 {
                        // страна запасного ещё не проверена: до проверки соединения с сервисами ИИ ждут
                        if self.gate.guarded() {
                            self.gate.set(GateState::Hold);
                        }
                        self.switch_active(&order[0].id, &e.id).await;
                        self.gate.report(Report::Switched);
                    }
                    return Ok((s, (*e).clone()));
                }
                Err(err) => {
                    if i == 0 && order.len() > 1 {
                        self.logf(format!("{}: {err}, пробую запасной", e.name));
                    }
                    last = err;
                }
            }
        }
        // без прокси проверять нечего
        if !order.is_empty() {
            self.gate.report(Report::Failure);
        }
        Err(last)
    }

    /// Ждёт, пока sing-box этого прокси запустится или откажет. Запуск — не сбой: переходить из-за него на запасной нельзя.
    async fn vless_started(&self, id: &str, wait: Duration) {
        let started = Instant::now();
        while self.vless_ports.starting(id) && started.elapsed() < wait {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Сохранение и on_switch идут мимо рабочих потоков tokio: там DPAPI, запись на диск и настройки Windows.
    async fn switch_active(&self, was: &str, id: &str) {
        let (relay, was, id) = (self.clone(), was.to_string(), id.to_string());
        // ошибка здесь — только паника в on_switch: туннель уже открыт, клиент должен его получить
        let _ = tokio::task::spawn_blocking(move || relay.save_switch(&was, &id)).await;
    }

    /// Переключает активный прокси на запасной. Меняет только поле active и только если
    /// за это время активный не сменили вручную и запасной всё ещё есть в списке.
    fn save_switch(&self, was: &str, id: &str) {
        match Config::update(|c| Ok(switch_target(c, was, id))) {
            Ok((_, true)) => {
                self.logf(format!("переключился на запасной прокси {id}"));
                if let Some(cb) = &self.on_switch {
                    cb(id.to_string());
                }
            }
            Ok((_, false)) => {}
            Err(e) => self.logf(format!("не удалось сохранить переключение на запасной прокси: {e}")),
        }
    }

    /// Настройки из памяти; перечитываются, когда меняется файл. Если новый файл не читается, остаются прежние.
    fn loaded(&self) -> Loaded {
        // время берём до чтения: правка между ними заставит прочитать ещё раз, а не потеряется
        let mtime = std::fs::metadata(self.config_path.as_path()).and_then(|m| m.modified()).ok();
        let mut cached = lock(&self.cache);
        if cached.loaded.is_none() || mtime != cached.mtime {
            if let Ok(cfg) = Config::load() {
                *cached = Cached { loaded: Some(Loaded::new(cfg)), mtime };
            }
        }
        cached.loaded.clone().unwrap_or_else(|| Loaded::new(Config::default()))
    }

    fn config(&self) -> Arc<Config> {
        self.loaded().cfg
    }

    /// Есть ли что использовать: сохранён хотя бы один прокси.
    pub fn has_proxies(&self) -> bool {
        !self.config().proxies.is_empty()
    }

    fn logf(&self, s: String) {
        (self.log)(s)
    }
}

/// Решает, можно ли переключиться на запасной прокси, и переключает в переданной копии настроек.
/// Выбранный человеком прокси запоминается, чтобы программа вернулась на него, когда он оживёт.
pub fn switch_target(c: &mut Config, was: &str, id: &str) -> bool {
    let current = c.active_proxy().map(|e| e.id.clone()).unwrap_or_default();
    if current != was || current == id || !c.proxies.iter().any(|e| e.id == id) {
        return false;
    }
    c.active = id.to_string();
    if c.home_proxy.is_empty() {
        c.home_proxy = current;
    } else if c.home_proxy == id {
        c.home_proxy.clear();
    }
    true
}

/// Где искать порт: сначала сохранённый, потом диапазон релея.
fn port_candidates(preferred: u16) -> impl Iterator<Item = u16> {
    (preferred > 0).then_some(preferred).into_iter().chain(18765..18865)
}

/// Выбирает порт: сохранённый, если свободен, иначе первый свободный из диапазона.
pub async fn pick_port(preferred: u16) -> Result<(TcpListener, u16), String> {
    for p in port_candidates(preferred) {
        if let Ok(ln) = TcpListener::bind(("127.0.0.1", p)).await {
            return Ok((ln, p));
        }
    }
    Err("Не нашлось свободного порта для релея.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    // проверяется только список: занимать 18765 в тесте нельзя, там может работать настоящий AIRoute
    #[test]
    fn port_search_starts_with_the_saved_port_then_the_range() {
        let saved: Vec<u16> = port_candidates(50000).collect();
        assert_eq!((saved[0], saved[1], saved.last(), saved.len()), (50000, 18765, Some(&18864), 101));
        let fresh: Vec<u16> = port_candidates(0).collect();
        assert_eq!((fresh[0], fresh.len()), (18765, 100));
    }
}
