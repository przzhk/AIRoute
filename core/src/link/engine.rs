//! Исполняет решения `Machine`: спрашивает прокси и службы, переключает заслонку релея, замораживает программы,
//! переходит на запасной и возвращается с него. Всё, что касается Windows и окна, делает хозяин (`Host`).

use super::country::{judge, Answer, Verdict};
use super::probe::{alive, glance, survey, Kept, Patience, Ready, Refusal, Reply, Rhythm, Way};
use super::{Activity, Dear, Do, EventKind, Freeze, FrozenView, Hunt, Input, LinkEvent, LinkPhase, LinkView, Machine, Seen, Setup, Targets, Timing};
use crate::config::{Config, ProxyEntry};
use crate::relay::{identity, probe_connect, Gate, Report, TRAFFIC};
use crate::singbox::Ports;
use crate::{lock, platform};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::sync::{watch, Notify};
use tokio::task::JoinSet;

/// Как часто искать новые программы для заморозки, пока связи нет.
const FREEZE_AGAIN: i64 = 2_000;
/// Сколько ждать ответа прокси, на обе пробы вместе; у медленного срок растёт вместе с его задержкой. Короче, чем ждёт
/// само соединение: ложную тревогу отсекает вторая проба до другого, не связанного адреса — обе сразу молчат, только
/// когда молчит прокси.
const LIVE_TIMEOUT: u64 = 3_000;
const LIVE_TIMEOUT_MAX: u64 = 6_000;
/// Шаг следующих проб задумавшегося прокси.
const HEDGE: Duration = Duration::from_millis(300);
/// После первого подошедшего запасного — столько ещё ждать тех, что стоят в списке раньше.
const BETTER_BACKUP: Duration = Duration::from_millis(500);
const GEO_TIMEOUT: Duration = Duration::from_secs(6);
/// Сколько новые соединения не ждут ответа о стране, если не ответила ни одна служба, а прокси работает, мс.
const SILENCE: u64 = 30_000;
/// Как часто смотреть, запущены ли программы ИИ.
const LOOK_AGAIN: i64 = 10_000;
/// Компьютер проспал не меньше этого, мс: о сне могли и не известить.
const SLEPT: i64 = 3_000;
/// Столько Windows ждёт того, кого извещает о сне: программы должны успеть замёрзнуть до него.
const BEFORE_SLEEP: Duration = Duration::from_millis(1_500);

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

/// Настройки глазами связи.
pub fn snapshot_of(c: &Config, ports: Option<Ports>) -> Snapshot {
    let mut order: Vec<ProxyEntry> = c.upstream_order().into_iter().cloned().collect();
    // запасной с адресом самого релея отвечал бы через активный прокси и казался бы живым
    let mut first = true;
    order.retain(|e| std::mem::take(&mut first) || e.proxy.refuse_own_relay(c.relay_port).is_ok());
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
            proxy: active.map(|e| format!("{:x}", identity(e))).unwrap_or_default(),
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
    /// Сколько всего проспал компьютер, мс, на последнем пробуждении.
    slept: i64,
    /// На сколько часы Windows впереди наших, мс.
    ahead: i64,
    /// Когда смотрели, запущены ли программы, и что увидели.
    looked: i64,
    running: bool,
}

/// Куда держать пустое соединение и под каким номером сообщать о его конце.
type Watched = Option<(u64, String, u16)>;

/// Время для сроков: идёт и во сне, но от перевода часов Windows не зависит.
struct Clock {
    born: i64,
    awake: u64,
}

/// Миллисекунды вместе со сном. `Instant` на macOS во сне стоит, а CLOCK_MONOTONIC_RAW — идёт.
#[cfg(target_os = "macos")]
fn with_sleep_ms() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: структуру заполняет система
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC_RAW, &mut t) };
    t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000
}

#[cfg(not(target_os = "macos"))]
fn with_sleep_ms() -> i64 {
    static BORN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    BORN.get_or_init(Instant::now).elapsed().as_millis() as i64
}

impl Clock {
    fn now(&self) -> i64 {
        // с запасом от нуля: ноль у сроков значит «давно»
        with_sleep_ms() - self.born + 1_000_000
    }

    /// Сколько компьютер проспал с запуска.
    fn slept(&self) -> i64 {
        with_sleep_ms() - self.born - (platform::awake_ms() - self.awake) as i64
    }
}

/// Замораживает и отпускает программы своим потоком: сторож может думать секундами, а связь ждать его не должна.
#[derive(Default)]
struct Hands {
    wish: Mutex<Wish>,
    changed: Condvar,
    /// Занят, пока программы замораживают или отпускают.
    acting: Mutex<()>,
}

#[derive(Default)]
struct Wish {
    freeze: bool,
    asked: u64,
    done: u64,
    over: bool,
}

impl Hands {
    fn ask(&self, freeze: bool) {
        let mut wish = lock(&self.wish);
        wish.freeze = freeze;
        wish.asked += 1;
        self.changed.notify_all();
    }

    /// Ждёт, пока сделают то, о чём уже попросили.
    fn wait(&self, limit: Duration) {
        let wish = lock(&self.wish);
        let asked = wish.asked;
        drop(self.changed.wait_timeout_while(wish, limit, |w| w.done < asked && !w.over));
    }

    /// Отпускает всё сразу; начатая заморозка успеет закончиться, новая не начнётся.
    fn thaw(&self, freezer: &dyn Freeze) {
        lock(&self.wish).freeze = false;
        let _acting = lock(&self.acting);
        freezer.thaw();
    }

    fn work(&self, freezer: &dyn Freeze, tell: impl Fn(Result<Vec<FrozenView>, usize>)) {
        loop {
            let wish = lock(&self.wish);
            let wish = self.changed.wait_while(wish, |w| w.done == w.asked && !w.over).unwrap_or_else(|e| e.into_inner());
            if wish.over {
                return;
            }
            let asked = wish.asked;
            drop(wish);
            let result = {
                let _acting = lock(&self.acting);
                // желание могло смениться, пока ждали очереди
                let freeze = lock(&self.wish).freeze;
                if freeze { Ok(freezer.freeze()) } else { Err(freezer.thaw()) }
            };
            lock(&self.wish).done = asked;
            self.changed.notify_all();
            tell(result);
        }
    }
}

/// Обычные задержки активного прокси: по открытому соединению и до нового.
#[derive(Clone, Copy, Default)]
struct Delays {
    beat: Rhythm,
    open: Rhythm,
    /// Последний замер пути туда и обратно, мс.
    last: u64,
}

impl Delays {
    fn beat(&mut self, ms: u64) {
        self.beat.note(ms);
        self.last = ms;
    }

    /// Новому туннелю с ответом нужны два пути.
    fn opened(&mut self, ms: u64) {
        self.open.note(ms);
        self.last = ms / 2;
    }

    /// Сколько ждать ответа. Обычный — один путь туда и обратно по открытому соединению, а новому туннелю второй пробы
    /// нужно два-три.
    fn limit(&self) -> Duration {
        let usual = if self.beat.usual() > 0 { self.beat.usual() } else { self.open.usual() / 2 };
        // канал забивается внезапно, а обычная задержка догоняет замеры медленно
        Duration::from_millis((usual.max(self.last) * 6).clamp(LIVE_TIMEOUT, LIVE_TIMEOUT_MAX))
    }

    fn patience(&self, hunt: Option<Hunt>) -> Patience {
        let limit = self.limit();
        match hunt {
            None => Patience { late: self.beat.late(), late_open: self.open.late(), again: HEDGE, limit, forgive: Duration::ZERO },
            Some(Hunt { every, forgive }) => {
                let every = Duration::from_millis(every as u64);
                let forgive = Duration::from_millis(forgive as u64).min(limit);
                Patience { late: every, late_open: every, again: every, limit, forgive }
            }
        }
    }
}

struct Core {
    state: Mutex<State>,
    clock: Clock,
    gate: Arc<Gate>,
    freezer: Arc<dyn Freeze>,
    hands: Arc<Hands>,
    host: Arc<dyn Host>,
    targets: Targets,
    timing: Timing,
    wake: Notify,
    watched: watch::Sender<Watched>,
    asks: UnboundedSender<Do>,
    queue: Mutex<Option<UnboundedReceiver<Do>>>,
    kept: Kept,
    delays: Mutex<Delays>,
    /// Прошлый взгляд опоздал.
    late: AtomicBool,
    /// Туннель, которым нашёлся оживший прокси, и когда он открыт: по нему сразу спросят о стране.
    ready: Mutex<Option<(u64, Ready)>>,
    /// Настройки читаются и применяются по очереди: иначе прежние могли бы лечь поверх новых.
    refreshing: Mutex<()>,
    turn: AtomicUsize,
}

impl Drop for Core {
    fn drop(&mut self) {
        lock(&self.hands.wish).over = true;
        self.hands.changed.notify_all();
    }
}

#[derive(Clone)]
pub struct Link {
    core: Arc<Core>,
}

/// Часы Windows: для журнала и окна.
fn wall() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl Link {
    pub fn new(host: Arc<dyn Host>, freezer: Arc<dyn Freeze>, targets: Targets, timing: Timing) -> Link {
        let (asks, queue) = unbounded_channel();
        let clock = Clock { born: with_sleep_ms(), awake: platform::awake_ms() };
        let core = Arc::new(Core {
            state: Mutex::new(State {
                machine: Machine::new(timing, clock.now(), wall() as u64 | 1),
                snapshot: Snapshot::default(),
                frozen: vec![],
                holding: false,
                last_freeze: 0,
                ip: String::new(),
                published: None,
                stopped: false,
                slept: 0,
                ahead: wall() - clock.now(),
                looked: 0,
                running: false,
            }),
            clock,
            gate: Arc::default(),
            freezer: freezer.clone(),
            hands: Arc::default(),
            host,
            targets,
            timing,
            wake: Notify::new(),
            watched: Default::default(),
            asks,
            queue: Mutex::new(Some(queue)),
            kept: Kept::default(),
            delays: Default::default(),
            late: Default::default(),
            ready: Default::default(),
            refreshing: Default::default(),
            turn: AtomicUsize::new(0),
        });
        let link = Link { core };
        let weak = Arc::downgrade(&link.core);
        link.core.gate.on_report(move |what| {
            let Some(core) = weak.upgrade() else { return };
            let link = Link { core };
            match what {
                Report::Failure => link.suspect(),
                Report::Unproven(of) => {
                    // релей уже взял другой прокси, а мы о нём ещё не знаем
                    let known = lock(&link.core.state).snapshot.order.first().map(identity);
                    if known != Some(of) {
                        link.refresh();
                    }
                    link.feed(Input::Unproven);
                }
                Report::Traffic => link.tick(),
                Report::Opened(ms) => link.core.host.latency(Some(ms)),
            }
        });
        let (hands, weak) = (link.core.hands.clone(), Arc::downgrade(&link.core));
        let tell = move |result| {
            if let Some(core) = weak.upgrade() {
                Link { core }.handled(result);
            }
        };
        let work = move || hands.work(&*freezer, tell);
        std::thread::Builder::new().name("freeze".into()).spawn(work).expect(if cfg!(windows) { "Windows не дала запустить поток заморозки" } else { "система не дала запустить поток заморозки" });
        link
    }

    /// Заслонка для релея: одна на все его перезапуски.
    pub fn gate(&self) -> Arc<Gate> {
        self.core.gate.clone()
    }

    /// Настройки изменились.
    pub fn refresh(&self) {
        let _one = lock(&self.core.refreshing);
        let Some(snapshot) = self.core.host.snapshot() else { return };
        let setup = snapshot.setup.clone();
        {
            let mut state = lock(&self.core.state);
            if state.snapshot.setup.proxy != setup.proxy {
                self.core.gate.new_route(snapshot.order.first().map_or(0, identity));
                // адрес выхода и задержки — прежнего прокси
                state.ip.clear();
                *lock(&self.core.delays) = Delays::default();
                self.core.late.store(false, Ordering::Relaxed);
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
        self.core.hands.wait(BEFORE_SLEEP);
    }

    pub fn resume(&self) {
        lock(&self.core.state).slept = self.core.clock.slept();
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
        self.core.gate.doubt();
        // открытое соединение отказа новым не увидит: проба пойдёт по новому
        self.core.kept.forget();
        self.feed(Input::Suspicion);
    }

    /// Всё разморозить и ничего больше не делать: выход, обновление, удаление.
    pub fn stop(&self) {
        let mut state = lock(&self.core.state);
        state.stopped = true;
        self.core.hands.thaw(&*self.core.freezer);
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
        // ответы на вопросы, заданные до остановки, пропали
        self.feed(Input::Restart);
    }

    fn feed(&self, input: Input) {
        let core = &self.core;
        let mut state = lock(&core.state);
        if state.stopped {
            return;
        }
        let at = core.clock.now();
        let tick = matches!(input, Input::Tick { .. });
        let epoch = state.machine.epoch();
        let asks = state.machine.step(at, input);
        if state.machine.epoch() != epoch {
            core.gate.unprove();
            core.kept.forget();
            *lock(&core.ready) = None;
        }
        core.gate.strict(state.machine.guarding() && state.machine.phase() != LinkPhase::Off);
        core.gate.set(state.machine.gate());
        // в журнале сначала причина («связь пропала»), потом следствие («заморожены»)
        for ask in &asks {
            if let Do::Event(kind, text) = ask {
                core.host.event(LinkEvent { ts: wall(), kind: *kind, text: text.clone() });
            }
        }
        self.keep_frozen(&mut state, at, tick);
        for ask in asks {
            match ask {
                Do::Event(..) => {}
                Do::Notify(title, body) => core.host.notify(&title, &body),
                Do::Unprove => core.gate.unprove(),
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
        self.publish(&mut state);
        drop(state);
        core.wake.notify_one();
    }

    fn publish(&self, state: &mut State) {
        // сроки окну нужны по часам Windows; мелкий сдвиг не повод рисовать заново
        let ahead = wall() - self.core.clock.now();
        if (ahead - state.ahead).abs() > 1_000 {
            state.ahead = ahead;
        }
        let mut link = state.machine.view();
        link.since += state.ahead;
        link.next_try_at = link.next_try_at.map(|at| at + state.ahead);
        let view = View {
            link,
            frozen: state.frozen.clone(),
            released: state.machine.released(),
            country: state.machine.country().to_string(),
            ip: if state.machine.phase() == LinkPhase::Off { String::new() } else { state.ip.clone() },
        };
        if state.published.as_ref() != Some(&view) {
            state.published = Some(view.clone());
            self.core.host.publish(view);
        }
    }

    /// Просит заморозить или отпустить программы по решению машины.
    fn keep_frozen(&self, state: &mut State, at: i64, tick: bool) {
        let want = state.machine.frozen();
        if want && (!state.holding || tick && at - state.last_freeze >= FREEZE_AGAIN) {
            state.holding = true;
            state.last_freeze = at;
            self.core.hands.ask(true);
        } else if !want && state.holding {
            state.holding = false;
            state.frozen.clear();
            self.core.hands.ask(false);
        }
    }

    /// Программы заморожены (полный список) или отпущены (сколько процессов).
    fn handled(&self, result: Result<Vec<FrozenView>, usize>) {
        let mut state = lock(&self.core.state);
        if state.stopped {
            return;
        }
        let event = |kind, text| self.core.host.event(LinkEvent { ts: wall(), kind, text });
        match result {
            // пока замораживали, связь вернулась: следом идёт просьба отпустить
            Ok(_) if !state.holding => {}
            Ok(frozen) => {
                let new: Vec<&str> = frozen.iter().filter(|f| !state.frozen.iter().any(|old| old.id == f.id)).map(|f| f.name.as_str()).collect();
                if !new.is_empty() {
                    event(EventKind::Frozen, format!("Заморожены: {}", new.join(", ")));
                }
                state.frozen = frozen;
            }
            Err(0) => {}
            Err(_) => event(EventKind::Thawed, "Программы разморожены".into()),
        }
        self.publish(&mut state);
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
        let at = self.core.clock.now();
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
            // без срока ждать нечего: выключенный AIRoute ничего не спрашивает
            let wait = due.map(|at| Duration::from_millis((at - self.core.clock.now()).clamp(20, 600_000) as u64));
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
                    if self.core.clock.slept() - lock(&self.core.state).slept > SLEPT {
                        self.resume();
                    }
                    self.tick();
                }
                _ = self.core.wake.notified() => {}
            }
        }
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
        let reply = alive(way, &self.core.targets, None, true, Delays::default().patience(None), || {}, |_| false).await.ok()?;
        let ready = if let Reply::Opened(_, ready) = reply { ready } else { None };
        Some(judge(&survey(way, &self.core.targets, true, 0, ready, GEO_TIMEOUT).await))
    }

    /// Запасной, который отвечает и выходит в разрешённой стране, названной через него самого: «неизвестно» не годится.
    /// Спрашиваются все сразу, но из ответивших выбирается тот, что раньше в списке.
    async fn find_backup(&self, snapshot: &Snapshot, ports: &Ports) -> Option<(ProxyEntry, String)> {
        let mut asking = JoinSet::new();
        for (i, entry) in snapshot.order.iter().enumerate().skip(1) {
            let (link, way) = (self.clone(), Way { entry: entry.clone(), ports: ports.clone() });
            asking.spawn(async move { (i, link.examine(&way).await) });
        }
        let mut best: Option<(usize, String)> = None;
        let mut waiting: Vec<usize> = (1..snapshot.order.len()).collect();
        let mut until = tokio::time::Instant::now() + Duration::from_secs(30);
        while best.as_ref().is_none_or(|(i, _)| waiting.iter().any(|w| w < i)) {
            let Ok(Some(Ok((i, verdict)))) = tokio::time::timeout_at(until, asking.join_next()).await else { break };
            waiting.retain(|w| *w != i);
            if let Some(Verdict::Allowed(country)) = verdict {
                if best.is_none() {
                    until = tokio::time::Instant::now() + BETTER_BACKUP;
                }
                if best.as_ref().is_none_or(|(b, _)| i < *b) {
                    best = Some((i, country));
                }
            }
        }
        best.map(|(i, country)| (snapshot.order[i].clone(), country))
    }

    /// Запоминает задержку и туннель удачной пробы.
    fn note_reply(&self, result: Result<Reply, Refusal>, hunting: bool) -> Result<(), String> {
        let core = &self.core;
        let mut delays = lock(&core.delays);
        let ms = match result {
            Ok(Reply::Beat(ms)) => {
                delays.beat(ms);
                ms
            }
            Ok(Reply::Opened(ms, ready)) => {
                if hunting {
                    *lock(&core.ready) = ready.map(|r| (core.gate.now().saturating_sub(ms), r));
                } else {
                    delays.opened(ms);
                }
                ms
            }
            Ok(Reply::Heard) => return Ok(()),
            Err(e) => {
                core.host.latency(None);
                return Err(e.why);
            }
        };
        core.host.latency(Some(ms));
        Ok(())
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
            Do::Live { epoch, hunt } => {
                if matches!(phase, LinkPhase::Reconnecting | LinkPhase::Offline) {
                    self.core.host.revive();
                }
                let core = &self.core;
                let patience = lock(&core.delays).patience(hunt);
                let doubt = || self.feed(Input::Doubt { epoch });
                let heard = |at| core.gate.heard_since(at);
                let result = alive(&way(active), &core.targets, Some(&core.kept), hunt.is_some(), patience, doubt, heard).await;
                let result = self.note_reply(result, hunt.is_some());
                self.feed(Input::Alive { epoch, result, dear: core.kept.dear(&active.proxy) });
            }
            Do::Glance { epoch } => {
                let limit = lock(&self.core.delays).limit();
                // куда прокси не пускает, туда и не смотреть
                let mut seen = match self.core.kept.dear(&active.proxy) {
                    Dear::Always => Seen::Nothing,
                    _ => glance(&way(active), &self.core.targets.glance, limit).await,
                };
                // одно опоздание проверит открытое соединение, а второе подряд — это уже отказ новым
                if self.core.late.swap(seen == Seen::Late, Ordering::Relaxed) && seen == Seen::Late {
                    self.core.late.store(false, Ordering::Relaxed);
                    seen = Seen::Refused;
                }
                if seen == Seen::Refused {
                    // открытое соединение отказа новым не увидит: проба пойдёт по новому
                    self.core.kept.forget();
                }
                self.feed(Input::Glance { epoch, seen });
            }
            Do::Geo { epoch, full } => {
                let turn = self.core.turn.fetch_add(1, Ordering::Relaxed);
                let ready = lock(&self.core.ready).take();
                // выход у туннеля тот, что был при его открытии
                let since = ready.as_ref().map_or_else(|| self.core.gate.now(), |(at, _)| *at);
                let answers: Vec<Answer> = survey(&way(active), &self.core.targets, full, turn, ready.map(|(_, r)| r), GEO_TIMEOUT).await;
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
                let good = match verdict {
                    Verdict::Allowed(_) => Some(0),
                    // не назвал никто: до следующего вопроса верим последней подтверждённой стране, а не держим всех
                    Verdict::Silent if full => Some(SILENCE),
                    _ => None,
                };
                self.feed(Input::Geo { epoch, full, verdict, exits });
                let state = lock(&self.core.state);
                if let Some(good) = good.filter(|_| state.machine.epoch() == epoch && state.machine.phase() == LinkPhase::Online) {
                    self.core.gate.prove(since, good);
                }
            }
            Do::Backups { search } => {
                if let Some((backup, country)) = self.find_backup(&snapshot, &ports).await {
                    // пока искали, прокси мог ожить, а человек — передумать
                    let wanted = {
                        let state = lock(&self.core.state);
                        !state.stopped && state.machine.wants_backup(search)
                    };
                    if wanted && self.core.host.switch(&active.id, &backup.id) {
                        self.refresh();
                        self.feed(Input::Switched { name: label(&backup), country });
                    }
                }
                self.feed(Input::SearchOver { search });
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
            Do::Event(..) | Do::Notify(..) | Do::Unprove => {}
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
        // запасным не бывает сам релей
        let mut looped = Config { relay_port: 18_765, ..c.clone() };
        looped.proxies[0].proxy = parse_proxy("127.0.0.1:18765").unwrap();
        assert_eq!(snapshot_of(&looped, None).order.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        // другой пароль — уже другой прокси, и сам пароль в ключе не лежит
        let mut changed = c.clone();
        changed.proxies[1].proxy.pass = "secret".into();
        let after = snapshot_of(&changed, None).setup.proxy;
        assert_ne!(after, s.setup.proxy);
        assert!(!after.contains("secret"), "{after}");
    }

    /// Было: срок считался по обычной задержке. На внезапно забитом канале новый туннель с ответом (два пути) и вторая
    /// проба (сомнение и ещё путь) в него не укладывались, и живой прокси объявлялся пропавшим.
    #[test]
    fn the_wait_follows_a_path_that_suddenly_became_slow() {
        let mut d = Delays::default();
        (0..50).for_each(|_| d.beat(80));
        assert_eq!(d.limit(), Duration::from_millis(LIVE_TIMEOUT));
        d.beat(1_600);
        let patience = d.patience(None);
        let trip = Duration::from_millis(1_600);
        assert!(patience.limit > trip * 2 && patience.limit > patience.late_open + trip * 2, "{patience:?}");
        d.beat(80);
        assert_eq!(d.limit(), Duration::from_millis(LIVE_TIMEOUT), "канал освободился — срок прежний");
        // то же по новому туннелю, когда открытого соединения нет
        let mut d = Delays::default();
        (0..50).for_each(|_| d.opened(160));
        d.opened(3_200);
        assert!(d.limit() > trip * 2, "{:?}", d.limit());
    }
}
