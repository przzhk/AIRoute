//! Исполняет решения `Machine`: спрашивает прокси и службы, переключает заслонку релея, замораживает программы,
//! переходит на запасной и возвращается с него. Всё, что касается Windows и окна, делает хозяин (`Host`).

use super::country::{judge, Answer, Verdict};
use super::probe::{alive, survey, Kept, Way};
use super::{Activity, Do, EventKind, Freeze, FrozenView, Input, LinkEvent, LinkPhase, LinkView, Machine, Setup, Targets, Timing};
use crate::config::{Config, ProxyEntry};
use crate::lock;
use crate::relay::{probe_connect, Gate, Report, TRAFFIC};
use crate::singbox::Ports;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::{watch, Notify};

/// Как часто искать новые программы для заморозки, пока связи нет.
const FREEZE_AGAIN: i64 = 2_000;
/// Сколько ждать ответа прокси, на обе пробы вместе; у медленного срок растёт вместе с его задержкой. Короче, чем ждёт
/// само соединение: ложную тревогу отсекает вторая проба до другого, не связанного адреса — обе сразу молчат, только
/// когда молчит прокси.
const LIVE_TIMEOUT: u64 = 3_000;
const LIVE_TIMEOUT_MAX: u64 = 6_000;
/// Через сколько молчания первой пробы начинать вторую (и придерживать новые соединения), мс: втрое дольше обычного
/// ответа. Ниже полусекунды один потерянный пакет уже придерживал бы.
const HEDGE: (u64, u64) = (500, 1_500);
const GEO_TIMEOUT: Duration = Duration::from_secs(6);
/// Сколько новые соединения не ждут ответа о стране, если не ответила ни одна служба, а прокси работает, мс.
const SILENCE: u64 = 30_000;
/// Как часто смотреть, запущены ли программы ИИ.
const LOOK_AGAIN: i64 = 10_000;
/// Часы убежали дальше ожидаемого на столько — компьютер спал, даже если об этом не известили.
const SLEPT: i64 = 20_000;

/// Что связи нужно знать о настройках.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub setup: Setup,
    /// Активный прокси, за ним запасные в порядке списка; при работе на запасном выбранный человеком — первый из них.
    pub order: Vec<ProxyEntry>,
    pub home: Option<ProxyEntry>,
    /// None — релея нет, портов sing-box тоже.
    pub ports: Option<Ports>,
}

/// Отличает прокси от прокси: правка адреса или пароля — уже другой. Сам пароль не хранится.
fn key(e: &ProxyEntry) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let p = &e.proxy;
    (&p.scheme, &p.host, p.port, &p.user, &p.pass).hash(&mut hasher);
    format!("{} {:x}", e.id, hasher.finish())
}

/// Настройки глазами связи.
pub fn snapshot_of(c: &Config, ports: Option<Ports>) -> Snapshot {
    let mut order: Vec<ProxyEntry> = c.upstream_order().into_iter().cloned().collect();
    let active = order.first();
    let home = c.proxies.iter().find(|e| e.id == c.home_proxy && active.is_some_and(|a| a.id != e.id)).cloned();
    if let Some(home) = &home {
        if let Some(i) = order.iter().position(|e| e.id == home.id).filter(|&i| i > 1) {
            let e = order.remove(i);
            order.insert(1, e);
        }
    }
    let active = order.first();
    Snapshot {
        setup: Setup {
            enabled: c.system_pac && active.is_some(),
            protect: c.protect,
            freeze: c.freeze,
            proxy: active.map(key).unwrap_or_default(),
            backups: order.len() > 1,
            home: home.as_ref().map(label),
        },
        order,
        home,
        ports,
    }
}

fn label(e: &ProxyEntry) -> String {
    if e.name.is_empty() {
        e.proxy.display()
    } else {
        e.name.clone()
    }
}

/// Что показывать в окне.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub link: LinkView,
    pub frozen: Vec<FrozenView>,
    pub released: bool,
    /// Пусто — пока не известны.
    pub country: String,
    pub ip: String,
}

/// Связь с внешним миром. Методы вызываются изнутри связи: они не должны ждать замков настроек и звать `Link`.
pub trait Host: Send + Sync + 'static {
    /// None — настройки сейчас не читаются: всё остаётся как было (иначе защита снялась бы из-за порчи файла).
    fn snapshot(&self) -> Option<Snapshot>;
    /// Запущена ли программа ИИ. Зовётся не чаще раза в десять секунд.
    fn programs_running(&self) -> bool;
    /// Сделать активным `to`, если активен всё ещё `from`, и запомнить выбор человека.
    fn switch(&self, from: &str, to: &str) -> bool;
    /// Поднять то, что могло упасть (sing-box), перед новой попыткой.
    fn revive(&self);
    fn publish(&self, view: View);
    fn event(&self, event: LinkEvent);
    fn notify(&self, title: &str, body: &str);
    /// Очередная проверка живости: за сколько ответил прокси, None — не ответил.
    fn latency(&self, ms: Option<u64>);
}

struct State {
    machine: Machine,
    snapshot: Snapshot,
    frozen: Vec<FrozenView>,
    holding: bool,
    last_freeze: i64,
    ip: String,
    published: Option<View>,
    /// Связь остановлена: программа закрывается, замораживать больше нельзя.
    stopped: bool,
    woke_at: i64,
    /// Когда смотрели, запущены ли программы, и что увидели.
    looked: i64,
    running: bool,
}

/// Куда держать пустое соединение и под каким номером сообщать о его конце.
type Watched = Option<(u64, String, u16)>;

struct Core {
    state: Mutex<State>,
    gate: Arc<Gate>,
    freezer: Arc<dyn Freeze>,
    host: Arc<dyn Host>,
    targets: Targets,
    timing: Timing,
    wake: Notify,
    watched: watch::Sender<Watched>,
    asks: UnboundedSender<Do>,
    queue: Mutex<Option<UnboundedReceiver<Do>>>,
    kept: Kept,
    /// Последние задержки живого прокси, мс: от них зависит, сколько ждать ответа.
    delays: Mutex<VecDeque<u64>>,
    turn: AtomicUsize,
}

#[derive(Clone)]
pub struct Link {
    core: Arc<Core>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Link {
    pub fn new(host: Arc<dyn Host>, freezer: Arc<dyn Freeze>, targets: Targets, timing: Timing) -> Link {
        let (asks, queue) = unbounded_channel();
        let seed = now() as u64 | 1;
        let core = Arc::new(Core {
            state: Mutex::new(State {
                machine: Machine::new(timing, now(), seed),
                snapshot: Snapshot::default(),
                frozen: vec![],
                holding: false,
                last_freeze: 0,
                ip: String::new(),
                published: None,
                stopped: false,
                woke_at: 0,
                looked: 0,
                running: false,
            }),
            gate: Arc::default(),
            freezer,
            host,
            targets,
            timing,
            wake: Notify::new(),
            watched: Default::default(),
            asks,
            queue: Mutex::new(Some(queue)),
            kept: Kept::default(),
            delays: Default::default(),
            turn: AtomicUsize::new(0),
        });
        let link = Link { core };
        let weak = Arc::downgrade(&link.core);
        link.core.gate.on_report(move |what| {
            let Some(core) = weak.upgrade() else { return };
            let link = Link { core };
            match what {
                Report::Failure => link.suspect(),
                Report::Unproven => link.feed(Input::Unproven),
                Report::Traffic => link.tick(),
                Report::Opened(ms) => link.core.host.latency(Some(ms)),
            }
        });
        link
    }

    /// Заслонка для релея: одна на все его перезапуски.
    pub fn gate(&self) -> Arc<Gate> {
        self.core.gate.clone()
    }

    /// Настройки изменились.
    pub fn refresh(&self) {
        let Some(snapshot) = self.core.host.snapshot() else { return };
        let setup = snapshot.setup.clone();
        {
            let mut state = lock(&self.core.state);
            if state.snapshot.setup.proxy != setup.proxy {
                self.core.gate.new_route();
                // адрес выхода и задержки — прежнего прокси
                state.ip.clear();
                lock(&self.core.delays).clear();
            }
            state.snapshot = snapshot;
        }
        self.feed(Input::Setup(setup));
        // сразу узнать, пользуются ли сервисами: от этого зависит, как часто проверять
        self.tick();
    }

    /// None — релей слушает, Some — почему нет.
    pub fn relay(&self, down: Option<String>) {
        // порты sing-box у нового релея свои
        if let Some(snapshot) = self.core.host.snapshot() {
            lock(&self.core.state).snapshot.ports = snapshot.ports;
        }
        self.feed(Input::Relay(down));
    }

    pub fn network(&self, up: bool) {
        self.feed(Input::Network { up });
    }

    /// Вызывается прямо из извещения о сне: заслонка закрывается и программы замораживаются до возврата.
    pub fn suspend(&self) {
        self.feed(Input::Suspend);
    }

    pub fn resume(&self) {
        lock(&self.core.state).woke_at = now();
        self.feed(Input::Resume);
    }

    pub fn retry(&self) {
        self.feed(Input::Retry);
    }

    pub fn recheck(&self) {
        self.feed(Input::Recheck);
    }

    pub fn release(&self) {
        self.feed(Input::Release);
    }

    /// Прокси перестал жить вне очереди (например, завершился sing-box).
    pub fn suspect(&self) {
        self.core.gate.unprove();
        // открытое соединение отказа новым не увидит: проба пойдёт по новому
        self.core.kept.forget();
        self.feed(Input::Suspicion);
    }

    /// Всё разморозить и ничего больше не делать: выход, обновление, удаление.
    pub fn stop(&self) {
        let mut state = lock(&self.core.state);
        state.stopped = true;
        self.core.freezer.thaw();
        state.frozen.clear();
        state.holding = false;
        self.core.watched.send_replace(None);
        self.core.kept.forget();
        // заслонка остаётся как есть: пока настройки Windows не возвращены, закрытое должно оставаться закрытым
        self.core.wake.notify_one();
    }

    /// Обновление не установилось: связь работает дальше.
    pub fn start_again(&self) {
        lock(&self.core.state).stopped = false;
        self.refresh();
    }

    fn feed(&self, input: Input) {
        let core = &self.core;
        let mut state = lock(&core.state);
        if state.stopped {
            return;
        }
        let at = now();
        let tick = matches!(input, Input::Tick { .. });
        let epoch = state.machine.epoch();
        let asks = state.machine.step(at, input);
        if state.machine.epoch() != epoch {
            core.gate.unprove();
            core.kept.forget();
        }
        core.gate.strict(state.machine.guarding() && state.machine.phase() != LinkPhase::Off);
        core.gate.set(state.machine.gate());
        // в журнале сначала причина («связь пропала»), потом следствие («заморожены»)
        for ask in &asks {
            if let Do::Event(kind, text) = ask {
                core.host.event(LinkEvent { ts: at, kind: *kind, text: text.clone() });
            }
        }
        self.keep_frozen(&mut state, at, tick);
        for ask in asks {
            match ask {
                Do::Event(..) => {}
                Do::Notify(title, body) => core.host.notify(&title, &body),
                other => {
                    let _ = core.asks.send(other);
                }
            }
        }
        // через sing-box конец соединения видит он сам, а не мы
        let watched = state.machine.watching().and_then(|epoch| {
            let active = state.snapshot.order.first().filter(|e| !e.proxy.via_singbox())?;
            Some((epoch, active.proxy.host.clone(), active.proxy.port))
        });
        core.watched.send_if_modified(|was| std::mem::replace(was, watched.clone()) != watched);
        let view = View {
            link: state.machine.view(),
            frozen: state.frozen.clone(),
            released: state.machine.released(),
            country: state.machine.country().to_string(),
            ip: if state.machine.phase() == LinkPhase::Off { String::new() } else { state.ip.clone() },
        };
        if state.published.as_ref() != Some(&view) {
            state.published = Some(view.clone());
            core.host.publish(view);
        }
        drop(state);
        core.wake.notify_one();
    }

    /// Замораживает или отпускает программы по решению машины.
    fn keep_frozen(&self, state: &mut State, at: i64, tick: bool) {
        let core = &self.core;
        let want = state.machine.frozen();
        if want && (!state.holding || tick && at - state.last_freeze >= FREEZE_AGAIN) {
            state.holding = true;
            state.last_freeze = at;
            let frozen = core.freezer.freeze();
            let new: Vec<&str> = frozen.iter().filter(|f| !state.frozen.iter().any(|old| old.id == f.id)).map(|f| f.name.as_str()).collect();
            if !new.is_empty() {
                let text = format!("Заморожены: {}", new.join(", "));
                core.host.event(LinkEvent { ts: at, kind: EventKind::Frozen, text });
            }
            state.frozen = frozen;
        } else if !want && state.holding {
            state.holding = false;
            state.frozen.clear();
            if core.freezer.thaw() > 0 {
                core.host.event(LinkEvent { ts: at, kind: EventKind::Thawed, text: "Программы разморожены".into() });
            }
        }
    }

    fn deadline(&self) -> Option<i64> {
        let state = lock(&self.core.state);
        if state.stopped {
            return None;
        }
        let again = state.holding.then(|| state.last_freeze + FREEZE_AGAIN);
        state.machine.deadline().into_iter().chain(again).min()
    }

    fn tick(&self) {
        let activity = self.activity();
        let heard = self.core.gate.heard_ago().map(|ago| ago.as_millis() as i64);
        self.feed(Input::Tick { activity, heard });
    }

    fn activity(&self) -> Activity {
        if self.core.gate.used_within(TRAFFIC) {
            return Activity::Traffic;
        }
        let at = now();
        let running = {
            let mut state = lock(&self.core.state);
            if at - state.looked >= LOOK_AGAIN {
                state.looked = at;
                state.running = self.core.host.programs_running();
            }
            state.running
        };
        if running || self.core.gate.open_tunnels() > 0 {
            Activity::Running
        } else {
            Activity::None
        }
    }

    /// Главный цикл: сроки и вопросы. Заканчивается только вместе с программой.
    pub async fn run(self) {
        let Some(mut queue) = lock(&self.core.queue).take() else { return };
        tokio::spawn(self.clone().watch(self.core.watched.subscribe()));
        loop {
            let due = self.deadline();
            let before = now();
            // без срока ждать нечего: выключенный AIRoute ничего не спрашивает
            let wait = due.map(|at| Duration::from_millis((at - before).clamp(20, 600_000) as u64));
            let sleep = async {
                match wait {
                    Some(wait) => tokio::time::sleep(wait).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                ask = queue.recv() => match ask {
                    Some(ask) => {
                        tokio::spawn(self.clone().answer(ask));
                    }
                    None => return,
                },
                _ = sleep => {
                    let slept = wait.is_some_and(|wait| now() - before > wait.as_millis() as i64 + SLEPT);
                    if slept && now() - lock(&self.core.state).woke_at > SLEPT {
                        self.resume();
                    }
                    self.tick();
                }
                _ = self.core.wake.notified() => {}
            }
        }
    }

    /// Обычный (срединный) ответ прокси, мс.
    fn typical(&self) -> u64 {
        let mut delays: Vec<u64> = lock(&self.core.delays).iter().copied().collect();
        delays.sort_unstable();
        delays.get(delays.len() / 2).copied().unwrap_or(0)
    }

    /// Обычный ответ — один путь туда и обратно по открытому соединению, а новому туннелю второй пробы нужно два-три.
    fn timeout(&self) -> Duration {
        Duration::from_millis((self.typical() * 6).clamp(LIVE_TIMEOUT, LIVE_TIMEOUT_MAX))
    }

    async fn check_alive(&self, way: &Way, kept: Option<&Kept>, doubt: impl FnOnce()) -> Result<u64, String> {
        let hedge = Duration::from_millis((self.typical() * 3).clamp(HEDGE.0, HEDGE.1));
        alive(way, &self.core.targets, kept, self.timeout(), hedge, doubt).await
    }

    /// Пустое соединение с активным прокси: пока всё спокойно, оно только ждёт, и его конец виден сразу, а не к сроку
    /// пробы. Ничего не чинит и не решает: конец — повод для обычной проверки. Молчание так не заметить.
    async fn watch(self, mut watched: watch::Receiver<Watched>) {
        // при каком номере было прошлое, сколько соединений подряд прожили недолго и когда можно открыть следующее
        let (mut of, mut short, mut after) = (0, 0, Instant::now());
        let pauses = self.core.timing.watch_again.map(|ms| Duration::from_millis(ms as u64));
        loop {
            let target = watched.borrow_and_update().clone();
            let Some((epoch, host, port)) = target else {
                if watched.changed().await.is_err() {
                    return;
                }
                continue;
            };
            // номер сменился — был обрыв, другая сеть, сон или другой прокси: прежние концы не его привычка
            if of != epoch {
                (of, short, after) = (epoch, 0, Instant::now());
            }
            let mut opened = None;
            let held = async {
                tokio::time::sleep_until(after.into()).await;
                if let Ok(Ok(mut stream)) = tokio::time::timeout(Duration::from_secs(3), probe_connect(&host, port)).await {
                    opened = Some(Instant::now());
                    let mut read = [0u8; 256];
                    while stream.read(&mut read).await.is_ok_and(|n| n > 0) {}
                    self.feed(Input::Closed { epoch });
                }
            };
            // связь переменилась — прежнее соединение закрывается тем, что его бросили
            let ended = tokio::select! {
                _ = held => true,
                changed = watched.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    false
                }
            };
            let long = opened.is_some_and(|at| at.elapsed().as_millis() >= self.core.timing.watch_long as u128);
            if long {
                short = 0;
            }
            // прокси, закрывающий пустые соединения, не должен крутить нас без паузы
            if ended {
                after = Instant::now() + pauses[short.min(pauses.len() - 1)];
                short += 1;
            }
        }
    }

    /// Живость и страна запасного или выбранного прокси — через него самого.
    async fn examine(&self, way: &Way) -> Option<Verdict> {
        self.check_alive(way, None, || {}).await.ok()?;
        Some(judge(&survey(way, &self.core.targets, true, 0, GEO_TIMEOUT).await))
    }

    async fn answer(self, ask: Do) {
        let (snapshot, phase) = {
            let state = lock(&self.core.state);
            (state.snapshot.clone(), state.machine.phase())
        };
        let ports = snapshot.ports.clone().unwrap_or_default();
        let way = |entry: &ProxyEntry| Way { entry: entry.clone(), ports: ports.clone() };
        let Some(active) = snapshot.order.first() else { return };
        match ask {
            Do::Live { epoch } => {
                if matches!(phase, LinkPhase::Reconnecting | LinkPhase::Offline) {
                    self.core.host.revive();
                }
                let link = self.clone();
                let result = self.check_alive(&way(active), Some(&self.core.kept), move || link.feed(Input::Doubt { epoch })).await;
                if let Ok(ms) = result {
                    let mut delays = lock(&self.core.delays);
                    delays.push_back(ms);
                    if delays.len() > 16 {
                        delays.pop_front();
                    }
                }
                self.core.host.latency(result.as_ref().ok().copied());
                // через sing-box и без порта 80 проба и раньше была такой же по цене
                let proxy = &active.proxy;
                let dear = proxy.via_singbox() || self.core.kept.refuses(proxy);
                let answered = result.is_ok();
                self.feed(Input::Alive { epoch, result: result.map(drop), dear });
                let age = Duration::from_millis(self.core.timing.renew as u64);
                if answered && !self.core.kept.renew(&way(active), &self.core.targets.plain[0], age, self.timeout()).await {
                    self.suspect();
                }
            }
            Do::Geo { epoch, full } => {
                let turn = self.core.turn.fetch_add(1, Ordering::Relaxed);
                let mut since = self.core.gate.now();
                let answers: Vec<Answer> = survey(&way(active), &self.core.targets, full, turn, GEO_TIMEOUT).await;
                // адрес — тот, который видят службы на адресах сервисов ИИ
                let ip = answers.iter().filter(|a| !a.ip.is_empty()).max_by_key(|a| a.ai).map(|a| a.ip.clone());
                if let Some(ip) = ip {
                    let mut state = lock(&self.core.state);
                    if state.machine.epoch() == epoch {
                        state.ip = ip;
                    }
                }
                let exits = answers.iter().filter(|a| a.ai && !a.ip.is_empty()).map(|a| (a.from.clone(), a.ip.clone())).collect();
                let verdict = judge(&answers);
                let proof = match verdict {
                    Verdict::Allowed(_) => true,
                    // не назвал никто: до следующего вопроса верим последней подтверждённой стране, а не держим всех
                    Verdict::Silent if full => {
                        since += SILENCE;
                        true
                    }
                    _ => false,
                };
                self.feed(Input::Geo { epoch, full, verdict, exits });
                let state = lock(&self.core.state);
                if proof && state.machine.epoch() == epoch && state.machine.phase() == LinkPhase::Online {
                    self.core.gate.prove(since);
                }
            }
            Do::Backups => {
                for backup in snapshot.order.iter().skip(1) {
                    // только с разрешённой страной, названной через сам запасной: «неизвестно» не годится
                    let Some(Verdict::Allowed(country)) = self.examine(&way(backup)).await else { continue };
                    if self.core.host.switch(&active.id, &backup.id) {
                        self.refresh();
                        self.feed(Input::Switched { name: label(backup), country });
                        self.feed(Input::NoBackup);
                        return;
                    }
                }
                self.feed(Input::NoBackup);
            }
            Do::CheckHome { epoch } => {
                let Some(home) = &snapshot.home else { return };
                let answer = self.examine(&way(home)).await;
                let ok = matches!(answer, Some(Verdict::Allowed(_)));
                self.feed(Input::Home { epoch, ok, blocked: matches!(answer, Some(Verdict::Blocked(_))) });
            }
            Do::ReturnHome => {
                if let Some(home) = &snapshot.home {
                    if self.core.host.switch(&active.id, &home.id) {
                        self.refresh();
                    }
                }
            }
            Do::Event(..) | Do::Notify(..) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProxyEntry;
    use crate::proxy::parse_proxy;

    fn entry(id: &str, host: &str) -> ProxyEntry {
        ProxyEntry { id: id.into(), name: id.to_uppercase(), proxy: parse_proxy(&format!("{host}:8080")).unwrap() }
    }

    #[test]
    fn snapshot_puts_the_chosen_proxy_first_among_backups() {
        let c = Config {
            proxies: vec![entry("a", "10.0.0.1"), entry("b", "10.0.0.2"), entry("c", "10.0.0.3")],
            active: "b".into(),
            home_proxy: "c".into(),
            system_pac: true,
            failover: true,
            ..Config::default()
        };
        let s = snapshot_of(&c, None);
        assert_eq!(s.order.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
        assert_eq!((s.setup.enabled, s.setup.backups, s.setup.home.as_deref()), (true, true, Some("C")));
        let off = snapshot_of(&Config { system_pac: false, home_proxy: "b".into(), failover: false, ..c.clone() }, None);
        assert_eq!((off.setup.enabled, off.setup.backups, off.setup.home, off.order.len()), (false, false, None, 1));
        // другой пароль — уже другой прокси, и сам пароль в ключе не лежит
        let mut changed = c.clone();
        changed.proxies[1].proxy.pass = "secret".into();
        let after = snapshot_of(&changed, None).setup.proxy;
        assert_ne!(after, s.setup.proxy);
        assert!(!after.contains("secret"), "{after}");
    }
}
