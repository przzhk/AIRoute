//! Локальный релей: HTTP-прокси на 127.0.0.1 без пароля, который передаёт
//! соединения вышестоящему прокси с логином и паролем и отдаёт /proxy.pac.

mod gate;
mod guard;
mod local;
mod server;
mod streams;
mod upstream;

pub(crate) use gate::identity;
pub use gate::{Gate, GateState, Report, TRAFFIC};
pub use guard::stand_in;
pub use local::{guard_serves, relay_alive, request_quit};
pub(crate) use upstream::{probe_connect, probe_tunnel, tls, TunnelError};
pub use upstream::{open_tunnel, Stream};

use crate::config::{config_path, Config, ProxyEntry};
use crate::lock;
use crate::route::Rules;
use crate::singbox::{LogFn, Ports};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tokio::net::TcpListener;

pub type Callback = LogFn;

/// Сколько ждать прокси.
const PRIMARY_WAIT: Duration = Duration::from_secs(20);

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
    /// Завершение проходит через владельца релея, чтобы вернуть настройки Windows.
    pub on_quit: Option<Arc<dyn Fn() + Send + Sync>>,
    pub stats: Arc<crate::stats::Counters>,
    /// Локальные порты sing-box: id прокси -> порт.
    pub singbox_ports: Ports,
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
            on_quit: None,
            stats: Default::default(),
            singbox_ports: Default::default(),
            gate: Default::default(),
        }
    }

    /// Открывает туннель до target через активный прокси. Вид ошибки решает, что ответить клиенту.
    async fn dial(&self, target: &str) -> Result<(Box<dyn Stream>, ProxyEntry), TunnelError> {
        self.dial_by(&self.active()?, target).await
    }

    fn active(&self) -> Result<ProxyEntry, TunnelError> {
        self.config().active_proxy().cloned().ok_or_else(|| "Прокси ещё не сохранён".into())
    }

    async fn dial_by(&self, e: &ProxyEntry, target: &str) -> Result<(Box<dyn Stream>, ProxyEntry), TunnelError> {
        // такой прокси мог попасть из файла, и порт релея мог смениться уже после сохранения
        e.proxy.refuse_own_relay(self.port)?;
        // на запасной релей не переходит: его страна не проверена, а сбой одного сайта — не сбой прокси.
        // Переходит связь, спросив страну через сам запасной.
        let started = Instant::now();
        if e.proxy.via_singbox() {
            self.singbox_started(&e.id).await;
        }
        let refused = {
            let gate = self.gate.clone();
            Arc::new(move || gate.report(Report::Failure))
        };
        let opening = upstream::open(&e.proxy, &self.singbox_ports, &e.id, target, PRIMARY_WAIT.saturating_sub(started.elapsed()));
        match upstream::telling(refused, opening).await {
            Ok(s) => Ok((s, e.clone())),
            Err(err) => {
                self.gate.report(Report::Failure);
                Err(err)
            }
        }
    }

    /// Ждёт, пока sing-box этого прокси запустится или откажет. Запуск — не сбой.
    async fn singbox_started(&self, id: &str) {
        let started = Instant::now();
        while self.singbox_ports.starting(id) && started.elapsed() < PRIMARY_WAIT {
            tokio::time::sleep(Duration::from_millis(50)).await;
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
