//! Связь целиком: настоящие пробы и релей против фальшивого прокси на этом компьютере, заморозка поддельная.
//! Замеры «от поломки прокси до закрытой заслонки» долгие и запускаются отдельно:
//! `cargo test -p airoute-core --test link_engine -- --ignored --nocapture --test-threads=1`

mod relay_support;

use airoute_core::config::Config;
use airoute_core::link::engine::{snapshot_of, Host, Link, Snapshot, View};
use airoute_core::link::{Freeze, FrozenView, LinkEvent, LinkPhase, Source, SourceKind, Targets, Timing};
use airoute_core::relay::{switch_target, GateState, Relay};
use airoute_core::singbox::Ports;
use relay_support::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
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

struct Proxy {
    port: u16,
    mode: tokio::sync::watch::Sender<Mode>,
    accepted: Arc<AtomicUsize>,
    /// Какие туннели через него просили.
    asked: Arc<Mutex<Vec<String>>>,
}

impl Proxy {
    fn start(mode: Mode) -> Proxy {
        let (tx, rx) = tokio::sync::watch::channel(mode);
        let (ready, port) = std::sync::mpsc::channel();
        let accepted = Arc::new(AtomicUsize::new(0));
        let counted = accepted.clone();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let noted = asked.clone();
        thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(serve_proxy(rx, ready, counted, noted));
        });
        Proxy { port: port.recv().unwrap(), mode: tx, accepted, asked }
    }

    /// Меняет поведение; открытые туннели при любой поломке обрываются или замолкают.
    fn set(&self, mode: Mode) {
        self.mode.send_replace(mode);
    }

    /// Просили ли туннель до настоящего сервиса ИИ: пробы теста ходят только на выдуманные адреса.
    fn saw(&self, target: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|t| t == target)
    }
}

async fn serve_proxy(mut mode: tokio::sync::watch::Receiver<Mode>, ready: std::sync::mpsc::Sender<u16>, accepted: Arc<AtomicUsize>, asked: Arc<Mutex<Vec<String>>>) {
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
                accepted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(connection(socket, mode.clone(), asked.clone()));
            }
        }
    }
}

/// Сайт, до которого прокси не пускает, хотя сам работает.
const BROKEN_SITE: &str = "api.openai.com:443";

async fn connection(mut socket: tokio::net::TcpStream, mode: tokio::sync::watch::Receiver<Mode>, log: Arc<Mutex<Vec<String>>>) {
    let served = async {
        let asked = head(&mut socket).await?;
        let target = asked.split_whitespace().nth(1)?.to_string();
        log.lock().unwrap().push(target.clone());
        let now = *mode.borrow();
        match now {
            Mode::Silent => std::future::pending().await,
            Mode::Errors => socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await.ok(),
            Mode::Refused => None,
            Mode::Up(_) if target == BROKEN_SITE => socket.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await.ok(),
            Mode::Up(country) => {
                socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.ok()?;
                if target.ends_with(".test:80") {
                    head(&mut socket).await?;
                    let answer = format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nip=192.0.2.1\nloc={country}\n");
                    socket.write_all(answer.as_bytes()).await.ok()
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
    }
}

#[derive(Default)]
struct Freezer {
    held: Mutex<bool>,
    freezes: AtomicUsize,
    thaws: AtomicUsize,
}

impl Freeze for Freezer {
    fn freeze(&self) -> Vec<FrozenView> {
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
    fn frozen(&self) -> Vec<FrozenView> {
        let held = *self.held.lock().unwrap();
        held.then(|| FrozenView { id: "claude".into(), name: "Claude".into(), processes: 2, since: 1 }).into_iter().collect()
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
    closed: std::sync::atomic::AtomicBool,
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
    let mut c = save(proxies.iter().enumerate().map(|(i, p)| plain(&format!("p{i}"), p.port)).collect());
    (c.system_pac, c.protect, c.freeze) = (true, true, true);
    write(&c);
    let window = Arc::new(Window::default());
    let freezer = Arc::new(Freezer::default());
    let link = Link::new(window.clone(), freezer.clone(), targets(), timing);
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let relay = listener.local_addr().unwrap().port();
    let mut server = Relay::new(relay, Arc::new(|_| {}));
    server.gate = link.gate();
    server.vless_ports = window.ports.clone();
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
    Timing { live: 200, live_running: 200, live_idle: 200, geo_active: 500, geo_quiet: 500, confirm: 200, settle: 50, home: 200, home_rarely: 200, home_steady: 500, blocked: [200; 5], ..Timing::default() }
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
    w.wait(LinkPhase::Online, SECS(10));
    let c = Config::load().unwrap();
    assert_eq!((c.home_proxy.as_str(), w.window.view.lock().unwrap().link.on_backup), ("", false));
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
    let probes = || proxy.asked.lock().unwrap().iter().filter(|t| *t == "live-a.example:443").count();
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
    let never = 600_000;
    let w = start(&[&proxy], Timing { live: never, live_running: never, live_idle: never, geo_active: never, geo_quiet: never, ..quick() });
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

/// Замеры с настоящими сроками: от поломки прокси до закрытой заслонки.
#[test]
#[ignore = "долгий замер: -- --ignored --nocapture"]
fn measure_time_to_shut_the_gate() {
    let _home = home();
    let proxy = Proxy::start(Mode::Up("DE"));
    let w = start(&[&proxy], Timing::default());
    w.wait(LinkPhase::Online, SECS(20));
    println!("| поломка | программы ИИ | замеров | мин, с | медиана, с | макс, с |\n|---|---|---|---|---|---|");
    let run = |name: &str, mode: Mode, trials: u32, busy: bool| {
        let mut times = vec![];
        for trial in 0..trials {
            // поломка в разные моменты между проверками
            thread::sleep(Duration::from_millis(1_000 + 1_700 * u64::from(trial)));
            if busy {
                // настоящий обмен прямо перед поломкой; соединение закрыто, чтобы его обрыв не подсказал о ней
                let (mut tunnel, _) = w.connect("api.anthropic.com:443");
                tunnel.write_all(b"ping").unwrap();
                read_exactly(&mut tunnel, 4);
            }
            proxy.set(mode);
            let t = Instant::now();
            while w.link.gate().state() != GateState::Shut {
                assert!(t.elapsed() < SECS(700), "{name}: заслонка не закрылась");
                thread::sleep(Duration::from_millis(2));
            }
            times.push(t.elapsed().as_secs_f64());
            proxy.set(Mode::Up("DE"));
            w.link.retry();
            w.wait(LinkPhase::Online, SECS(30));
            // дождаться второго ответа о стране: замер начинается из спокойного состояния
            thread::sleep(SECS(6));
        }
        eprintln!("{name}, обмен {busy}: {times:.2?}");
        times.sort_by(f64::total_cmp);
        let how = if busy { "идёт обмен" } else { "только запущены" };
        println!("| {name} | {how} | {} | {:.2} | {:.2} | {:.2} |", times.len(), times[0], times[times.len() / 2], times[times.len() - 1]);
    };
    // сначала без обмена: после первого соединения связь пять минут считает, что сервисами пользуются
    for busy in [false, true] {
        run("соединение отклонено", Mode::Refused, 6, busy);
        run("тишина (пакеты теряются)", Mode::Silent, 6, busy);
        run("прокси отвечает ошибкой", Mode::Errors, 6, busy);
    }
    run("страна сменилась на RU", Mode::Up("RU"), 2, true);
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
        let (connections, spent) = (proxy.accepted.load(Ordering::SeqCst), cpu());
        thread::sleep(SECS(150));
        let connections = proxy.accepted.load(Ordering::SeqCst) - connections;
        println!("{title}: за 150 с соединений с прокси {connections}, процессор {:?}", cpu() - spent);
    }
}
