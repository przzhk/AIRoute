//! Связь целиком: настоящие пробы и релей против фальшивого прокси на этом компьютере, заморозка поддельная.
//! Замеры «от поломки прокси до закрытой заслонки» долгие и запускаются отдельно:
//! `cargo test -p airoute-core --test link_engine -- --ignored --nocapture --test-threads=1`

mod relay_support;

use airoute_core::config::Config;
use airoute_core::link::engine::{snapshot_of, Host, Link, Snapshot, View};
use airoute_contract::AppId;
use airoute_core::link::{Freeze, FrozenView, LinkEvent, LinkPhase, Source, SourceKind, Targets, Timing};
use airoute_core::relay::{switch_target, GateState, Relay};
use airoute_core::singbox::Ports;
use relay_support::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Что сейчас делает фальшивый прокси.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Работает, выход в этой стране.
    Up(&'static str),
    /// Порт закрыт: соединение отклоняется.
    Refused,
    /// Соединение принимается, но в ответ — тишина (как при потерянных пакетах).
    Silent,
    /// На CONNECT отвечает ошибкой.
    Errors,
}

/// Что ещё фальшивый прокси умеет и что он видел.
#[derive(Default)]
struct Seen {
    accepted: AtomicUsize,
    /// Какие туннели через него просили.
    asked: Mutex<Vec<String>>,
    /// Ответов по открытому соединению на адреса проверки живости без TLS.
    beats: AtomicUsize,
    /// Соединения, по которым ничего не просили: открыты сейчас и были всего.
    silent_open: AtomicUsize,
    silent_ever: AtomicUsize,
    /// Через сколько мс закрывать такое соединение; 0 — не закрывать.
    close_silent_after: AtomicUsize,
    /// Что отвечать на туннель по порту 80 до адресов проверки живости: 0 — открыть, 1 — отказать, 2 — молчать.
    plain: AtomicUsize,
    /// Службы не называют адрес выхода.
    no_ip: AtomicBool,
    /// Чем отказывать новым туннелям (407, 502), не трогая открытых; 0 — не отказывать.
    refuse_new: AtomicUsize,
    /// Сколько мс молчать, прежде чем открыть новый туннель.
    queue_new: AtomicUsize,
}

struct Proxy {
    port: u16,
    mode: tokio::sync::watch::Sender<Mode>,
    seen: Arc<Seen>,
}

impl Proxy {
    fn start(mode: Mode) -> Proxy {
        let (tx, rx) = tokio::sync::watch::channel(mode);
        let (ready, port) = std::sync::mpsc::channel();
        let seen = Arc::new(Seen::default());
        let noted = seen.clone();
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(serve_proxy(rx, ready, noted));
        });
        Proxy { port: port.recv().unwrap(), mode: tx, seen }
    }

    /// Меняет поведение; открытые туннели при любой поломке обрываются или замолкают.
    fn set(&self, mode: Mode) {
        self.mode.send_replace(mode);
    }

    /// Просили ли туннель до настоящего сервиса ИИ: пробы теста ходят только на выдуманные адреса.
    fn saw(&self, target: &str) -> bool {
        self.times(target) > 0
    }

    fn times(&self, target: &str) -> usize {
        self.seen.asked.lock().unwrap().iter().filter(|t| *t == target).count()
    }

    fn silent_open(&self) -> usize {
        self.seen.silent_open.load(Ordering::SeqCst)
    }
}

async fn serve_proxy(mut mode: tokio::sync::watch::Receiver<Mode>, ready: std::sync::mpsc::Sender<u16>, seen: Arc<Seen>) {
    let mut listener = Some(tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap());
    let port = listener.as_ref().unwrap().local_addr().unwrap().port();
    ready.send(port).unwrap();
    loop {
        let now = *mode.borrow_and_update();
        if now == Mode::Refused {
            listener = None;
        } else {
            while listener.is_none() {
                listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.ok();
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        let accept = async {
            match &listener {
                Some(listener) => listener.accept().await.ok(),
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            changed = mode.changed() => if changed.is_err() { return },
            Some((socket, _)) = accept => {
                seen.accepted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(connection(socket, mode.clone(), seen.clone()));
            }
        }
    }
}

/// Сайт, до которого прокси не пускает, хотя сам работает.
const BROKEN_SITE: &str = "api.openai.com:443";

/// Задержка фальшивого прокси на каждый вопрос, мс.
static ROUND_TRIP: AtomicUsize = AtomicUsize::new(0);

/// Считает открытое молчащее соединение, пока живо.
struct Silent<'a>(&'a AtomicUsize);

impl Drop for Silent<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Первый запрос соединения; молчащее считается и, если так велено, закрывается.
async fn first_head(socket: &mut tokio::net::TcpStream, seen: &Seen) -> Option<String> {
    let mut asked = std::pin::pin!(head(socket));
    // пробы и релей просят сразу
    if let Ok(asked) = tokio::time::timeout(Duration::from_millis(100), &mut asked).await {
        return asked;
    }
    seen.silent_open.fetch_add(1, Ordering::SeqCst);
    seen.silent_ever.fetch_add(1, Ordering::SeqCst);
    let _counted = Silent(&seen.silent_open);
    match seen.close_silent_after.load(Ordering::SeqCst) {
        0 => asked.await,
        ms => tokio::time::timeout(Duration::from_millis(ms as u64), asked).await.ok().flatten(),
    }
}

async fn connection(mut socket: tokio::net::TcpStream, mode: tokio::sync::watch::Receiver<Mode>, seen: Arc<Seen>) {
    let served = async {
        let asked = first_head(&mut socket, &seen).await?;
        let pause = Duration::from_millis(ROUND_TRIP.load(Ordering::SeqCst) as u64);
        tokio::time::sleep(pause * 2).await;
        tokio::time::sleep(Duration::from_millis(seen.queue_new.load(Ordering::SeqCst) as u64)).await;
        let target = asked.split_whitespace().nth(1)?.to_string();
        seen.asked.lock().unwrap().push(target.clone());
        let now = *mode.borrow();
        let plain = target.ends_with(".example:80").then(|| seen.plain.load(Ordering::SeqCst));
        let refuse = seen.refuse_new.load(Ordering::SeqCst);
        if refuse > 0 {
            return socket.write_all(format!("HTTP/1.1 {refuse} No\r\n\r\n").as_bytes()).await.ok();
        }
        match now {
            Mode::Silent => std::future::pending().await,
            Mode::Errors => socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await.ok(),
            Mode::Refused => None,
            Mode::Up(_) if target == BROKEN_SITE => socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await.ok(),
            Mode::Up(_) if plain == Some(1) => socket.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await.ok(),
            Mode::Up(_) if plain == Some(2) => std::future::pending().await,
            Mode::Up(country) => {
                socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.ok()?;
                if target.ends_with(".test:80") {
                    head(&mut socket).await?;
                    tokio::time::sleep(pause).await;
                    let ip = if seen.no_ip.load(Ordering::SeqCst) { "" } else { "192.0.2.1" };
                    let answer = format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nip={ip}\nloc={country}\n");
                    socket.write_all(answer.as_bytes()).await.ok()
                } else if plain.is_some() {
                    // как служба проверки без TLS: по одному соединению отвечает сколько угодно раз
                    loop {
                        head(&mut socket).await?;
                        tokio::time::sleep(pause * 2).await;
                        seen.beats.fetch_add(1, Ordering::SeqCst);
                        socket.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await.ok()?;
                    }
                } else {
                    let (mut read, mut write) = socket.split();
                    tokio::io::copy(&mut read, &mut write).await.ok().map(drop)
                }
            }
        }
    };
    // поломка прокси рвёт и то, что уже открыто; смена страны — нет
    let mut changes = mode.clone();
    let broken = async {
        while changes.changed().await.is_ok() {
            if !matches!(*changes.borrow_and_update(), Mode::Up(_)) {
                return;
            }
        }
    };
    let broke = tokio::select! {
        _ = served => false,
        _ = broken => true,
    };
    let silent = *mode.borrow() == Mode::Silent;
    if broke && silent {
        // пакеты теряются: соединение не закрывается, но и не отвечает
        tokio::time::sleep(Duration::from_secs(120)).await;
    }
}

async fn head(socket: &mut tokio::net::TcpStream) -> Option<String> {
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        head.push(socket.read_u8().await.ok()?);
    }
    Some(String::from_utf8_lossy(&head).into_owned())
}

fn targets() -> Targets {
    let source = |host: &str| Source { host: host.into(), port: 80, path: "/cdn-cgi/trace".into(), tls: false, kind: SourceKind::Trace };
    Targets {
        live: [("live-a.example".into(), 443), ("live-b.example".into(), 443)],
        plain: [("plain-a.example".into(), 80, "/".into()), ("plain-b.example".into(), 80, "/".into())],
        ai: vec![source("ai.test"), source("ai2.test")],
        others: vec![source("one.test"), source("two.test")],
        glance: source("glance.test"),
    }
}

#[derive(Default)]
struct Freezer {
    held: Mutex<bool>,
    freezes: AtomicUsize,
    thaws: AtomicUsize,
    /// Сколько мс занимает заморозка.
    slow: AtomicUsize,
}

impl Freezer {
    fn frozen(&self) -> Vec<FrozenView> {
        let held = *self.held.lock().unwrap();
        held.then(|| FrozenView { id: AppId::Claude, name: "Claude".into(), processes: 2 }).into_iter().collect()
    }
}

impl Freeze for Freezer {
    fn freeze(&self) -> Vec<FrozenView> {
        thread::sleep(Duration::from_millis(self.slow.load(Ordering::SeqCst) as u64));
        *self.held.lock().unwrap() = true;
        self.freezes.fetch_add(1, Ordering::SeqCst);
        self.frozen()
    }
    fn thaw(&self) -> usize {
        if !std::mem::take(&mut *self.held.lock().unwrap()) {
            return 0;
        }
        self.thaws.fetch_add(1, Ordering::SeqCst);
        1
    }
}

#[derive(Default)]
struct Window {
    ports: Ports,
    view: Mutex<View>,
    events: Mutex<Vec<LinkEvent>>,
    notices: Mutex<Vec<String>>,
    latencies: Mutex<Vec<Option<u64>>>,
    /// Программы ИИ «закрыты»; по умолчанию они запущены.
    closed: AtomicBool,
}

impl Host for Window {
    fn snapshot(&self) -> Option<Snapshot> {
        Some(snapshot_of(&Config::load().ok()?, Some(self.ports.clone())))
    }
    fn switch(&self, from: &str, to: &str) -> bool {
        Config::update(|c| Ok(switch_target(c, from, to))).is_ok_and(|(_, done)| done)
    }
    fn programs_running(&self) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }
    fn revive(&self) {}
    fn publish(&self, view: View) {
        *self.view.lock().unwrap() = view;
    }
    fn event(&self, event: LinkEvent) {
        self.events.lock().unwrap().push(event);
    }
    fn notify(&self, title: &str, _: &str) {
        self.notices.lock().unwrap().push(title.into());
    }
    fn latency(&self, ms: Option<u64>) {
        self.latencies.lock().unwrap().push(ms);
    }
}

struct World {
    link: Link,
    window: Arc<Window>,
    freezer: Arc<Freezer>,
    relay: u16,
    _runtime: tokio::runtime::Runtime,
}

/// Настройки с этими прокси, релей с заслонкой связи и сама связь.
fn start(proxies: &[&Proxy], timing: Timing) -> World {
    start_with(proxies, timing, Window::default())
}

fn start_with(proxies: &[&Proxy], timing: Timing, window: Window) -> World {
    let mut c = save(proxies.iter().enumerate().map(|(i, p)| plain(&format!("p{i}"), p.port)).collect());
    (c.system_pac, c.protect, c.freeze) = (true, true, true);
    write(&c);
    let window = Arc::new(window);
    let freezer = Arc::new(Freezer::default());
    let link = Link::new(window.clone(), freezer.clone(), targets(), timing);
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let relay = listener.local_addr().unwrap().port();
    let mut server = Relay::new(relay, Arc::new(|_| {}));
    server.gate = link.gate();
    server.singbox_ports = window.ports.clone();
    runtime.spawn(server.serve(listener));
    link.refresh();
    runtime.spawn(link.clone().run());
    World { link, window, freezer, relay, _runtime: runtime }
}

impl World {
    fn phase(&self) -> LinkPhase {
        self.window.view.lock().unwrap().link.phase
    }

    fn wait(&self, phase: LinkPhase, within: Duration) -> Duration {
        let t = Instant::now();
        while self.phase() != phase {
            assert!(t.elapsed() < within, "не дождались {phase:?}, сейчас {:?}: {:?}", self.phase(), self.window.view.lock().unwrap().link.reason);
            thread::sleep(Duration::from_millis(5));
        }
        t.elapsed()
    }

    fn connect(&self, target: &str) -> (TcpStream, String) {
        let mut c = TcpStream::connect(("127.0.0.1", self.relay)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        c.write_all(format!("CONNECT {target} HTTP/1.1\r\n\r\n").as_bytes()).unwrap();
        let head = read_head(&mut c);
        (c, head.lines().next().unwrap_or("").to_string())
    }

    fn kinds(&self) -> Vec<String> {
        self.window.events.lock().unwrap().iter().map(|e| format!("{:?}", e.kind)).collect()
    }
}

fn quick() -> Timing {
    Timing { live: 200, live_running: 200, live_idle: 200, glance: 500, glance_running: 500, glance_idle: 500, geo_active: 500, geo_quiet: 500, confirm: 200, settle: 50, home: 200, home_rarely: 200, home_steady: 500, blocked: [200; 5], ..Timing::default() }
}

const SECS: fn(u64) -> Duration = Duration::from_secs;

fn closed(c: &mut TcpStream) -> bool {
    let mut b = [0u8; 16];
    matches!(c.read(&mut b), Ok(0) | Err(_))
}

#[test]
fn a_broken_proxy_shuts_tunnels_refuses_freezes_and_recovers() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    let view = w.window.view.lock().unwrap().clone();
    assert_eq!((view.country.as_str(), view.ip.as_str()), ("DE", "192.0.2.1"));
    let (mut tunnel, status) = w.connect("api.anthropic.com:443");
    assert!(status.contains("200"), "{status}");
    tunnel.write_all(b"ping").unwrap();
    assert_eq!(read_exactly(&mut tunnel, 4), b"ping");

    proxy.set(Mode::Errors);
    w.wait(LinkPhase::Reconnecting, SECS(10));
    assert!(closed(&mut tunnel), "открытый туннель закрывается");
    let t = Instant::now();
    let (_, status) = w.connect("api.anthropic.com:443");
    assert!(status.contains("503"), "{status}");
    assert!(t.elapsed() < SECS(1), "отказ сразу");
    assert_eq!(w.link.gate().state(), GateState::Shut);
    eventually("заморозка", || w.freezer.freezes.load(Ordering::SeqCst) > 0);

    proxy.set(Mode::Up("DE"));
    w.link.retry();
    w.wait(LinkPhase::Online, SECS(10));
    eventually("разморозка", || w.freezer.thaws.load(Ordering::SeqCst) == 1);
    let (_, status) = w.connect("api.anthropic.com:443");
    assert!(status.contains("200"), "{status}");
    assert_eq!(w.kinds(), ["Lost", "Frozen", "Back", "Thawed"]);
    assert!(w.window.latencies.lock().unwrap().iter().any(Option::is_some));
}

/// Страна сменилась между проверками по расписанию: новое соединение не должно выйти через неё ни разу.
#[test]
fn no_new_connection_leaves_through_a_country_that_has_just_changed() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], seldom());
    w.wait(LinkPhase::Online, SECS(10));
    assert!(w.connect("claude.ai:443").1.contains("200"));
    thread::sleep(Duration::from_millis(1_200));
    proxy.set(Mode::Up("RU"));
    let t = Instant::now();
    let answers: Vec<String> = thread::scope(|s| {
        let all: Vec<_> = (0..8).map(|_| s.spawn(|| w.connect("claude.ai:443").1)).collect();
        all.into_iter().map(|one| one.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|a| a.contains("503")), "{answers:?}");
    assert!(t.elapsed() < SECS(1), "{:?}", t.elapsed());
    assert_eq!(w.phase(), LinkPhase::Blocked);
}

/// Прокси пропал: оборвавшиеся соединения говорят об этом сразу, расписания ждать не нужно.
#[test]
fn a_dead_proxy_is_seen_by_its_broken_connections_at_once() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], seldom());
    w.wait(LinkPhase::Online, SECS(10));
    let (mut tunnel, _) = w.connect("api.anthropic.com:443");
    tunnel.write_all(b"ping").unwrap();
    read_exactly(&mut tunnel, 4);
    proxy.set(Mode::Refused);
    let t = Instant::now();
    assert!(closed(&mut tunnel));
    drop(tunnel);
    w.wait(LinkPhase::Reconnecting, SECS(5));
    assert!(t.elapsed() < Duration::from_millis(700), "{:?}", t.elapsed());
    eventually("заморозка", || w.freezer.freezes.load(Ordering::SeqCst) > 0);
}

#[test]
fn a_forbidden_country_shuts_the_gate_and_checks_of_the_program_still_pass() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    let (mut tunnel, _) = w.connect("claude.ai:443");
    proxy.set(Mode::Up("RU"));
    w.wait(LinkPhase::Blocked, SECS(10));
    assert!(closed(&mut tunnel));
    assert!(w.connect("claude.ai:443").1.contains("503"));
    // не сервисы ИИ и проверки самой программы проходят
    assert!(w.connect("example.com:443").1.contains("200"));
    let token = Config::load().unwrap().token;
    assert_eq!(token, "tok");
    let mut own = TcpStream::connect(("127.0.0.1", w.relay)).unwrap();
    own.write_all(b"CONNECT claude.ai:443 HTTP/1.1\r\nProxy-Authorization: Basic YWlyb3V0ZTp0b2s=\r\n\r\n").unwrap();
    assert!(read_head(&mut own).contains("200"));
    proxy.set(Mode::Up("NL"));
    w.wait(LinkPhase::Online, SECS(10));
    assert_eq!(*w.window.notices.lock().unwrap(), ["Страна прокси не подходит", "Прокси снова работает"]);
    // после остановки связь больше ничего не меняет
    w.link.stop();
    proxy.set(Mode::Up("RU"));
    thread::sleep(SECS(2));
    assert_eq!(w.phase(), LinkPhase::Online);
}

#[test]
fn a_backup_takes_over_and_the_chosen_proxy_comes_back() {
    let _home = home();
    let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("NL")));
    let w = start(&[&main, &backup], quick());
    w.wait(LinkPhase::Online, SECS(10));
    main.set(Mode::Refused);
    eventually("переход на запасной", || Config::load().unwrap().active == "p1");
    w.wait(LinkPhase::Online, SECS(10));
    let c = Config::load().unwrap();
    assert_eq!((c.home_proxy.as_str(), w.window.view.lock().unwrap().link.on_backup), ("p0", true));
    assert!(w.kinds().contains(&"Switched".to_string()), "{:?}", w.kinds());
    main.set(Mode::Up("DE"));
    eventually("возврат", || Config::load().unwrap().active == "p0");
    // настройки записываются раньше, чем о возврате узнаёт окно, а связь на запасном тоже Online
    eventually("окно знает о возврате", || !w.window.view.lock().unwrap().link.on_backup);
    w.wait(LinkPhase::Online, SECS(10));
    assert_eq!(Config::load().unwrap().home_proxy, "");
    assert!(w.kinds().contains(&"Returned".to_string()), "{:?}", w.kinds());
}

#[test]
fn a_backup_in_a_forbidden_country_is_not_taken() {
    let _home = home();
    let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("RU")));
    let w = start(&[&main, &backup], quick());
    w.wait(LinkPhase::Online, SECS(10));
    main.set(Mode::Refused);
    w.wait(LinkPhase::Reconnecting, SECS(10));
    thread::sleep(SECS(3));
    assert_eq!(Config::load().unwrap().active, "p0");
    assert!(w.connect("api.anthropic.com:443").1.contains("503"));
}

/// Релей сам на запасной не переходит: соединение с сервисом ИИ не уходит через прокси с непроверенной страной.
#[test]
fn a_service_never_goes_through_an_unchecked_backup() {
    let _home = home();
    let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("RU")));
    // связь сама проверяет редко: о поломке первым узнаёт релей
    let w = start(&[&main, &backup], Timing { live: 600_000, ..Timing::default() });
    w.wait(LinkPhase::Online, SECS(10));
    main.set(Mode::Refused);
    let (_, status) = w.connect("api.anthropic.com:443");
    assert!(!status.contains("200"), "{status}");
    // сбой соединения — повод проверить связь сразу
    w.wait(LinkPhase::Reconnecting, SECS(10));
    thread::sleep(SECS(2));
    assert!(!backup.saw("api.anthropic.com:443"));
    assert_eq!(Config::load().unwrap().active, "p0");
}

/// Пока по настоящим соединениям приходят данные, отдельных проб живости нет.
#[test]
fn real_traffic_replaces_the_liveness_probe() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    // редкая проба для графика в это время не попадёт
    let w = start(&[&proxy], Timing { live_idle: 60_000, ..quick() });
    w.wait(LinkPhase::Online, SECS(10));
    let (mut tunnel, _) = w.connect("api.anthropic.com:443");
    let probes = || proxy.seen.beats.load(Ordering::SeqCst);
    let mut ping = |for_: Duration| {
        let t = Instant::now();
        while t.elapsed() < for_ {
            tunnel.write_all(b"ping").unwrap();
            assert_eq!(read_exactly(&mut tunnel, 4), b"ping");
            thread::sleep(Duration::from_millis(30));
        }
    };
    ping(Duration::from_millis(400));
    let before = probes();
    ping(SECS(2));
    assert!(probes() - before <= 1, "проб при обмене: {}", probes() - before);
    let before = probes();
    thread::sleep(SECS(2));
    assert!(probes() - before >= 3, "в тишине пробы возвращаются: {}", probes() - before);
}

/// Неудавшееся настоящее соединение — повод проверить прокси сразу, не дожидаясь срока.
#[test]
fn a_failed_real_connect_is_checked_at_once() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start_with(&[&proxy], seldom(), programs_closed());
    w.wait(LinkPhase::Online, SECS(10));
    thread::sleep(SECS(1));
    proxy.set(Mode::Refused);
    thread::sleep(SECS(1));
    assert_eq!(w.phase(), LinkPhase::Online, "по расписанию проверять ещё рано");
    assert!(!w.connect("api.anthropic.com:443").1.contains("200"));
    let t = Instant::now();
    while w.phase() == LinkPhase::Online {
        assert!(t.elapsed() < SECS(8), "связь не проверили после отказа");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Отказ прокси для одного сайта — не отказ прокси: ни перехода на запасной, ни перерыва связи.
#[test]
fn a_failure_of_one_site_does_not_switch_proxies() {
    let _home = home();
    let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("NL")));
    let w = start(&[&main, &backup], quick());
    w.wait(LinkPhase::Online, SECS(10));
    for _ in 0..3 {
        let (_, status) = w.connect(BROKEN_SITE);
        assert!(!status.contains("200"), "{status}");
    }
    thread::sleep(SECS(2));
    assert_eq!((Config::load().unwrap().active.as_str(), w.phase()), ("p0", LinkPhase::Online));
    assert!(w.kinds().is_empty(), "{:?}", w.kinds());
    assert!(!backup.saw(BROKEN_SITE));
    assert!(w.connect("api.anthropic.com:443").1.contains("200"));
}

/// По расписанию в тесте идут только проверки живости.
fn no_country_schedule() -> Timing {
    let never = 600_000;
    Timing { glance: never, glance_running: never, glance_idle: never, geo_active: never, geo_quiet: never, ..quick() }
}

#[test]
fn a_proxy_that_refuses_new_connections_is_lost_though_the_kept_one_answers() {
    let _home = home();
    for code in [407, 502] {
        let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("NL")));
        let w = start(&[&main, &backup], no_country_schedule());
        w.wait(LinkPhase::Online, SECS(10));
        eventually("удар по открытому соединению", || main.seen.beats.load(Ordering::SeqCst) > 2);
        main.seen.refuse_new.store(code, Ordering::SeqCst);
        // пока новых никто не просит, открытое соединение отвечает
        thread::sleep(SECS(1));
        assert_eq!((Config::load().unwrap().active.as_str(), w.phase()), ("p0", LinkPhase::Online));
        assert!(w.connect("api.anthropic.com:443").1.starts_with("HTTP/1.1 502 "), "{code}");
        eventually("переход на запасной", || Config::load().unwrap().active == "p1");
        w.wait(LinkPhase::Online, SECS(10));
        assert!(w.kinds().contains(&"Lost".to_string()), "{:?}", w.kinds());
        w.link.stop();
    }
}

#[test]
fn new_connections_are_tried_now_and_then_even_if_nobody_asks() {
    let _home = home();
    let (main, backup) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("NL")));
    let w = start(&[&main, &backup], Timing { glance_running: 500, ..no_country_schedule() });
    w.wait(LinkPhase::Online, SECS(10));
    let before = main.seen.accepted.load(Ordering::SeqCst);
    thread::sleep(SECS(3));
    let renewed = main.seen.accepted.load(Ordering::SeqCst) - before;
    // новое — раз в полсекунды, а не на каждый из пятнадцати ударов
    assert!((2..=8).contains(&renewed), "{renewed}");
    assert_eq!((w.phase(), w.kinds().len()), (LinkPhase::Online, 0));
    main.seen.refuse_new.store(407, Ordering::SeqCst);
    eventually("переход на запасной", || Config::load().unwrap().active == "p1");
}

/// Прокси принимает новые соединения и молчит, а открытое отвечает: одного опоздания мало, двух подряд хватает.
#[test]
fn a_proxy_that_is_silent_to_new_connections_is_lost_though_the_kept_one_answers() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], Timing { glance_running: 500, ..no_country_schedule() });
    w.wait(LinkPhase::Online, SECS(10));
    eventually("удар по открытому соединению", || proxy.seen.beats.load(Ordering::SeqCst) > 2);
    proxy.seen.queue_new.store(60_000, Ordering::SeqCst);
    w.wait(LinkPhase::Reconnecting, SECS(20));
}

#[test]
fn a_storm_of_suspicions_opens_no_more_than_a_connection_a_second() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], no_country_schedule());
    w.wait(LinkPhase::Online, SECS(10));
    thread::sleep(SECS(1));
    let before = proxy.seen.accepted.load(Ordering::SeqCst);
    let t = Instant::now();
    while t.elapsed() < SECS(3) {
        w.link.suspect();
        thread::sleep(Duration::from_millis(10));
    }
    let opened = proxy.seen.accepted.load(Ordering::SeqCst) - before;
    // пробы и один вопрос о стране (раз в десять секунд)
    assert!(opened <= 4 + 2 * 2, "{opened}");
    assert_eq!(w.phase(), LinkPhase::Online);
}

fn programs_closed() -> Window {
    Window { closed: AtomicBool::new(true), ..Window::default() }
}

/// Проверки по расписанию так редки, что в тесте их нет.
fn seldom() -> Timing {
    Timing { live: 600_000, live_running: 600_000, live_idle: 600_000, ..no_country_schedule() }
}

#[test]
fn a_refusal_in_silence_is_seen_by_the_watch_connection() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], seldom());
    w.wait(LinkPhase::Online, SECS(10));
    eventually("пустое соединение", || proxy.silent_open() == 1);
    proxy.set(Mode::Refused);
    w.wait(LinkPhase::Reconnecting, SECS(1));
    eventually("заморозка", || w.freezer.freezes.load(Ordering::SeqCst) > 0);
    // это был обрыв, а не привычка прокси закрывать пустые соединения: после возврата оно открывается сразу
    proxy.set(Mode::Up("DE"));
    w.link.retry();
    w.wait(LinkPhase::Online, SECS(10));
    eventually("пустое соединение снова", || proxy.silent_open() == 1);
    proxy.set(Mode::Refused);
    w.wait(LinkPhase::Reconnecting, SECS(1));
}

#[test]
fn without_programs_there_is_no_watch_connection() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start_with(&[&proxy], quick(), programs_closed());
    w.wait(LinkPhase::Online, SECS(10));
    thread::sleep(SECS(1));
    assert_eq!(proxy.seen.silent_ever.load(Ordering::SeqCst), 0);
}

/// Прокси, закрывающий пустые соединения: каждый конец — одна проверка, а паузы растут, и связь не моргает.
#[test]
fn a_proxy_that_closes_idle_connections_is_asked_less_and_less() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    proxy.seen.close_silent_after.store(150, Ordering::SeqCst);
    let w = start(&[&proxy], Timing { watch_again: [200, 700, 1_500], watch_long: 60_000, ..seldom() });
    w.wait(LinkPhase::Online, SECS(10));
    thread::sleep(SECS(4));
    // сразу, через 0,35, ещё через 0,85 и ещё через 1,65 с
    let opened = proxy.seen.silent_ever.load(Ordering::SeqCst);
    assert!((3..=5).contains(&opened), "{opened}");
    assert!(proxy.seen.beats.load(Ordering::SeqCst) >= 3, "каждый конец — проверка");
    assert_eq!(w.phase(), LinkPhase::Online);
    assert!(w.kinds().is_empty(), "{:?}", w.kinds());
}

#[test]
fn the_watch_connection_follows_the_proxy_and_stops_at_once() {
    let _home = home();
    let (first, second) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Up("NL")));
    // второй — не запасной: переход делает человек
    let w = start(&[&first, &second], seldom());
    w.wait(LinkPhase::Online, SECS(10));
    eventually("пустое соединение", || first.silent_open() == 1);
    assert_eq!(second.silent_open(), 0);

    let choose = |id: &str, on: bool| {
        Config::update(|c| {
            (c.active, c.system_pac, c.failover) = (id.into(), on, false);
            Ok(())
        })
        .unwrap();
        w.link.refresh();
    };
    second.seen.no_ip.store(true, Ordering::SeqCst);
    choose("p1", true);
    eventually("соединение с новым прокси", || first.silent_open() == 0 && second.silent_open() == 1);
    w.wait(LinkPhase::Online, SECS(10));
    // адрес прежнего прокси не показывается как адрес этого
    eventually("адрес забыт", || w.window.view.lock().unwrap().ip.is_empty());
    assert_eq!(w.window.view.lock().unwrap().country, "NL");

    w.link.suspend();
    eventually("сон", || second.silent_open() == 0);
    w.link.resume();
    eventually("пробуждение", || second.silent_open() == 1);
    choose("p1", false);
    eventually("выключен", || second.silent_open() == 0);
    choose("p1", true);
    eventually("включён", || second.silent_open() == 1);
    w.link.stop();
    eventually("остановлен", || second.silent_open() == 0);
}

/// Проверка живости — маленький запрос по одному и тому же соединению, а молчание прокси она замечает за общий срок.
#[test]
fn the_heartbeat_keeps_one_connection_and_sees_a_silent_proxy() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    thread::sleep(SECS(2));
    assert!(proxy.seen.beats.load(Ordering::SeqCst) >= 5, "{}", proxy.seen.beats.load(Ordering::SeqCst));
    assert_eq!(proxy.times("plain-a.example:80"), 1);
    assert!(!proxy.saw("live-a.example:443") && !proxy.saw("live-b.example:443"));
    proxy.set(Mode::Silent);
    let took = w.wait(LinkPhase::Reconnecting, SECS(10));
    // срок ответа 3 с на обе пробы вместе, а не на каждую
    assert!(took < Duration::from_millis(3_900), "{took:?}");
}

/// Прокси вернулся: его находят сами попытки, ни срока, ни кнопки ждать не нужно.
#[test]
fn a_proxy_that_is_back_is_found_at_once() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], Timing::default());
    w.wait(LinkPhase::Online, SECS(10));
    for broken in [Mode::Refused, Mode::Silent] {
        eventually("пустое соединение", || proxy.silent_open() >= 1);
        proxy.set(broken);
        w.wait(LinkPhase::Reconnecting, SECS(12));
        thread::sleep(SECS(1));
        proxy.set(Mode::Up("DE"));
        let took = w.wait(LinkPhase::Online, SECS(10));
        assert!(took < Duration::from_millis(900), "{broken:?}: {took:?}");
        eventually("разморозка", || w.freezer.frozen().is_empty());
    }
}

/// Страна сменилась, а новых соединений никто не открывает: видно по взгляду на выход, до расписания.
#[test]
fn a_changed_country_is_seen_at_a_glance() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], Timing { glance_running: 300, ..seldom() });
    w.wait(LinkPhase::Online, SECS(10));
    let asked = proxy.times("ai.test:80") + proxy.times("ai2.test:80");
    thread::sleep(SECS(2));
    assert!(proxy.times("glance.test:80") >= 4);
    assert_eq!(proxy.times("ai.test:80") + proxy.times("ai2.test:80"), asked, "пока ничего не меняется, службы не спрашивают");
    proxy.set(Mode::Up("RU"));
    let took = w.wait(LinkPhase::Blocked, SECS(5));
    assert!(took < SECS(1), "{took:?}");
    eventually("заморозка", || w.freezer.freezes.load(Ordering::SeqCst) > 0);
}

/// Обновление не установилось: проба, которую застала остановка, пропала, но связь проверяет дальше.
#[test]
fn a_link_started_again_goes_on_checking() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    proxy.set(Mode::Silent);
    // проба ушла и ждёт ответа
    thread::sleep(SECS(1));
    w.link.stop();
    thread::sleep(SECS(4));
    w.link.start_again();
    w.wait(LinkPhase::Reconnecting, SECS(5));
    proxy.set(Mode::Up("DE"));
    w.wait(LinkPhase::Online, SECS(5));
}

/// Сторож замораживает долго: заслонка закрыта сразу, а возвращение прокси заморозки не ждёт.
#[test]
fn a_slow_freeze_holds_nobody() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    w.freezer.slow.store(2_000, Ordering::SeqCst);
    let t = Instant::now();
    proxy.set(Mode::Refused);
    w.wait(LinkPhase::Reconnecting, SECS(1));
    assert_eq!(w.link.gate().state(), GateState::Shut);
    proxy.set(Mode::Up("DE"));
    w.wait(LinkPhase::Online, SECS(1));
    assert!(t.elapsed() < Duration::from_millis(1_500), "{:?}", t.elapsed());
    // заморозка закончилась уже после возврата: программы всё равно отпущены
    eventually("заморозка и разморозка", || w.freezer.thaws.load(Ordering::SeqCst) == 1);
    assert!(w.freezer.frozen().is_empty() && w.window.view.lock().unwrap().frozen.is_empty());
}

/// Засыпающая Windows ждёт того, кого извещает: к возврату программы уже заморожены.
#[test]
fn before_sleep_programs_are_frozen_first() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    w.freezer.slow.store(300, Ordering::SeqCst);
    w.link.suspend();
    assert!(!w.freezer.frozen().is_empty());
    assert_eq!(w.link.gate().state(), GateState::Shut);
}

/// Один запасной молчит: переход его не ждёт, а из ответивших выбирается первый по списку.
#[test]
fn a_silent_backup_does_not_delay_the_switch() {
    let _home = home();
    let (main, silent) = (Proxy::start(Mode::Up("DE")), Proxy::start(Mode::Silent));
    let (second, third) = (Proxy::start(Mode::Up("NL")), Proxy::start(Mode::Up("FR")));
    let w = start(&[&main, &silent, &second, &third], quick());
    w.wait(LinkPhase::Online, SECS(10));
    let t = Instant::now();
    main.set(Mode::Refused);
    eventually("переход на запасной", || Config::load().unwrap().active == "p2");
    assert!(t.elapsed() < Duration::from_millis(1_500), "{:?}", t.elapsed());
}

/// Прокси без порта 80: проверка переходит на туннели и больше не придерживает соединения на каждом шаге.
fn a_proxy_without_port_80(how: usize) {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    proxy.seen.plain.store(how, Ordering::SeqCst);
    let w = start(&[&proxy], quick());
    w.wait(LinkPhase::Online, SECS(10));
    eventually("пробы туннелями", || proxy.times("live-a.example:443") >= 3);
    let asked = proxy.times("plain-a.example:80");
    let gate = w.link.gate();
    let t = Instant::now();
    while t.elapsed() < SECS(2) {
        assert_eq!((gate.state(), w.phase()), (GateState::Open, LinkPhase::Online));
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(proxy.times("plain-a.example:80"), asked);
}

#[test]
fn a_proxy_that_refuses_port_80_is_probed_by_tunnels() {
    a_proxy_without_port_80(1);
}

#[test]
fn a_proxy_that_drops_port_80_is_probed_by_tunnels() {
    a_proxy_without_port_80(2);
}

/// Сколько проходит от поломки до заморозки и сколько новых соединений за это время успевает выйти. Сроки настоящие.
/// Каждую поломку удобно мерить своим процессом: `AIROUTE_MEASURE=страна cargo test -p airoute-core --test link_engine measure_reaction -- --ignored --nocapture`
#[test]
#[ignore = "замер, около минуты на поломку"]
fn measure_reaction() {
    let _home = home();
    let only = std::env::var("AIROUTE_MEASURE").unwrap_or_default();
    let proxy = Proxy::start(Mode::Up("DE"));
    // путь до настоящего прокси и обратно занимает не ноль
    ROUND_TRIP.store(150, Ordering::SeqCst);
    let w = start(&[&proxy], Timing { confirm: 300, ..Timing::default() });
    w.wait(LinkPhase::Online, SECS(20));
    let cases = [
        ("страна", "страна сменилась на RU", Mode::Up("RU")),
        ("отказ", "соединение отклонено", Mode::Refused),
        ("тишина", "тишина (пакеты теряются)", Mode::Silent),
        ("ошибка", "прокси отвечает ошибкой", Mode::Errors),
    ];
    for (_, name, mode) in cases.into_iter().filter(|c| only.is_empty() || c.0 == only) {
        let (mut frozen, mut refused, mut last_leak, mut leaks) = (vec![], vec![], 0.0_f64, 0);
        for trial in 0..10 {
            let (mut tunnel, _) = w.connect("api.anthropic.com:443");
            tunnel.write_all(b"ping").unwrap();
            read_exactly(&mut tunnel, 4);
            // поломка в разные моменты; до неё программа тоже всё время открывает новые соединения
            let until = Instant::now() + Duration::from_millis(700 + 370 * trial);
            while Instant::now() < until {
                w.connect("claude.ai:443");
                thread::sleep(Duration::from_millis(100));
            }
            let froze = w.freezer.freezes.load(Ordering::SeqCst);
            proxy.set(mode);
            let t = Instant::now();
            let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
            // программа, как настоящая, открывает новое соединение каждые 100 мс
            let mut first = None;
            while w.freezer.freezes.load(Ordering::SeqCst) == froze || first.is_none() {
                assert!(t.elapsed() < SECS(60), "{name}: программы не заморожены");
                let began = ms(t);
                let answer = w.connect("claude.ai:443").1;
                if answer.contains("200") {
                    leaks += 1;
                    last_leak = last_leak.max(began);
                } else if first.is_none() {
                    first = Some(ms(t));
                }
                if w.freezer.freezes.load(Ordering::SeqCst) != froze && frozen.len() == trial as usize {
                    frozen.push(ms(t));
                }
                thread::sleep(Duration::from_millis(100));
            }
            if frozen.len() == trial as usize {
                frozen.push(ms(t));
            }
            refused.push(first.unwrap());
            proxy.set(Mode::Up("DE"));
            w.link.retry();
            w.wait(LinkPhase::Online, SECS(30));
            eventually("разморозка", || w.freezer.frozen().is_empty());
        }
        let show = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            format!("{:.0} / {:.0} / {:.0}", v[0], v[v.len() / 2], v[v.len() - 1])
        };
        println!("| {name} | первый отказ, мс: {} | заморозка, мс: {} | вышло новых соединений: {leaks}, последнее начато через {last_leak:.0} мс |", show(refused), show(frozen));
    }
}

/// Сколько стоит спокойная работа: соединения с прокси и время процессора за минуту (вместе с фальшивым прокси).
#[cfg(windows)]
#[test]
#[ignore = "долгий замер: -- --ignored --nocapture"]
fn measure_idle_cost() {
    fn cpu() -> Duration {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let mut t = [Default::default(); 4];
        let [created, exited, kernel, user] = &mut t;
        // SAFETY: четыре структуры под ответ, описатель своего процесса
        unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }.unwrap();
        let ticks = |f: windows::Win32::Foundation::FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime);
        Duration::from_nanos((ticks(t[2]) + ticks(t[3])) * 100)
    }
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], Timing::default());
    w.wait(LinkPhase::Online, SECS(20));
    for (title, closed) in [("программа запущена, обмена нет", false), ("программ нет", true)] {
        w.window.closed.store(closed, Ordering::SeqCst);
        thread::sleep(SECS(25));
        let (connections, spent) = (proxy.seen.accepted.load(Ordering::SeqCst), cpu());
        thread::sleep(SECS(150));
        let connections = proxy.seen.accepted.load(Ordering::SeqCst) - connections;
        println!("{title}: за 150 с соединений с прокси {connections}, процессор {:?}", cpu() - spent);
    }
}
