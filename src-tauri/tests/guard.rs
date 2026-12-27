//! Сторож целиком: настоящий airoute-guard.exe, подставные программы и подставная AIRoute. Замораживаются только
//! копии самого тестового exe в своих временных папках `airoute-test-…`; настройки Windows не читаются и не меняются.
#![cfg(windows)]

/// Подставные программы — те же, что в проверках ядра.
#[path = "../../core/src/freeze/testing.rs"]
#[allow(dead_code)]
mod testing;

mod platform {
    pub use airoute_core::platform::creation_time;
}

use airoute_core::freeze::rules::{Product, Rules};
use airoute_core::freeze::{GuardClient, WindowsFreezer};
use airoute_core::link::Freeze;
use airoute_core::platform::{hold, Method, Scanner, Watched, GUARD_WINDOW};
use airoute_core::relay::{guard_serves, request_quit};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use testing::{Dummy, Folder};

const GUARD: &str = env!("CARGO_BIN_EXE_airoute-guard");

/// Предохранители сторожа (только подставные программы, никаких настроек Windows) есть лишь в сборке с проверками.
fn fenced() {
    if cfg!(not(debug_assertions)) {
        panic!("только с CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true: без этого у сторожа нет предохранителей");
    }
}

/// Журнал сторожа, запущенного прямо из теста, — во временной папке, а не в настоящей %APPDATA%.
fn test_home() {
    fenced();
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let dir = tempfile::Builder::new().prefix("airoute-test-home-").tempdir().unwrap();
        std::env::set_var("AIROUTE_HOME", dir.path());
        dir
    });
}

fn rules(folder: &Folder) -> Rules {
    let images = vec![format!(r"{}\app\**", folder.path().display())];
    Rules { products: vec![Product { id: "claude".into(), name: "Claude".into(), images, ..Product::default() }], keep: vec![] }
}

fn client() -> Arc<GuardClient> {
    test_home();
    Arc::new(GuardClient::new(GUARD.into(), vec![]))
}

fn freezer(guard: &Arc<GuardClient>, folder: &Folder) -> WindowsFreezer {
    let rules = rules(folder);
    WindowsFreezer::new(guard.clone(), move || rules.clone(), |line| println!("{line}"))
}

fn eventually(what: &str, wait: Duration, mut done: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < wait, "не дождались: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
    started.elapsed()
}

#[test]
fn freezes_what_matches_catches_newcomers_and_thaws_when_dropped() {
    let folder = Folder::new();
    let (a, b) = (folder.dummy("app/a.exe"), folder.dummy("app/b.exe"));
    let other = folder.dummy("other/a.exe");
    let guard = client();
    let freezer = freezer(&guard, &folder);

    let frozen = freezer.freeze();
    assert_eq!(frozen.iter().map(|f| (f.id.as_str(), f.name.as_str(), f.processes)).collect::<Vec<_>>(), [("claude", "Claude", 2)]);
    assert!(!a.runs() && !b.runs() && other.runs());
    assert_eq!(freezer.freeze(), frozen, "повторная просьба ничего не меняет");

    // запущенное позже ловит сам сторож, без новой просьбы
    let late = folder.dummy_without_waiting("app/c.exe");
    eventually("новая программа заморожена", Duration::from_secs(3), || guard.frozen().first().is_some_and(|f| f.processes == 3));
    assert!(!late.runs());

    assert_eq!(freezer.thaw(), 3);
    assert!(a.runs() && b.runs());
    eventually("поздняя программа пошла", Duration::from_secs(20), || late.runs());
    std::thread::sleep(Duration::from_millis(1200));
    assert!(a.runs() && guard.frozen().is_empty(), "после разморозки сторож больше не замораживает");

    freezer.freeze();
    assert!(!a.runs());
    let pid = guard.pid().unwrap();
    drop(freezer);
    assert!(a.runs() && b.runs(), "выброшенная заморозка отпускает всё");
    assert_eq!(guard.pid(), Some(pid), "сторож остаётся");
}

#[test]
fn a_killed_guard_thaws_everything_and_is_started_again() {
    let folder = Folder::new();
    let d = folder.dummy("app/a.exe");
    let guard = client();
    let freezer = freezer(&guard, &folder);
    freezer.freeze();
    assert!(!d.runs());
    let first = guard.pid().unwrap();
    // номер своего сторожа: только что названный им самим
    assert!(Command::new("taskkill").args(["/F", "/PID", &first.to_string()]).output().unwrap().status.success());
    eventually("Windows разморозила сама", Duration::from_secs(2), || d.runs());
    assert_eq!(freezer.freeze().len(), 1, "сторож запущен снова и заморозил снова");
    assert!(!d.runs() && guard.pid().is_some_and(|p| p != first));
}

/// Перед обновлением программа ждёт ухода сторожа, чтобы его exe не мешал установщику.
#[test]
fn a_dismissed_guard_is_gone_while_the_program_stays() {
    let folder = Folder::new();
    let d = folder.dummy("app/a.exe");
    let guard = client();
    let freezer = freezer(&guard, &folder);
    freezer.freeze();
    let process = Watched::open(guard.pid().unwrap()).unwrap();
    let started = Instant::now();
    guard.dismiss();
    assert!(process.ends_within(Duration::ZERO), "сторож ушёл до возврата: {:?}", started.elapsed());
    assert!(started.elapsed() < Duration::from_millis(900), "{:?}", started.elapsed());
    assert!(d.runs() && freezer.thaw() == 0, "разморозка без сторожа его не запускает");
    assert!(guard.pid().is_none());
    assert_eq!(freezer.freeze().len(), 1, "после неудавшегося обновления всё работает снова");
}

/// Зависший сторож (здесь — сам замороженный) снимается по тайм-ауту, и всё, что он держал, оживает.
#[test]
fn a_hung_guard_is_ended() {
    test_home();
    let folder = Folder::new();
    let d = folder.dummy("app/a.exe");
    let exe = folder.path().join("guard").join("airoute-guard.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::copy(GUARD, &exe).unwrap();
    let guard = Arc::new(GuardClient::new(exe, vec![]));
    let freezer = freezer(&guard, &folder);
    freezer.freeze();
    let pid = guard.pid().unwrap();
    let it = Scanner::default().scan().into_iter().find(|p| p.pid == pid).unwrap();
    let _stuck = hold(pid, it.created, Method::detect(), |_, _| true).unwrap();
    assert!(!d.runs());
    let started = Instant::now();
    assert_eq!(freezer.thaw(), 0);
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    assert!(guard.pid().is_none());
    eventually("вместе со сторожем отпущено всё", Duration::from_secs(5), || d.runs());
}

#[test]
fn silence_of_the_program_thaws() {
    let folder = Folder::new();
    let d = folder.dummy("app/a.exe");
    let guard = client();
    let freezer = freezer(&guard, &folder);
    freezer.freeze();
    let started = Instant::now();
    assert!(!d.runs());
    std::thread::sleep(Duration::from_secs(8));
    assert!(!d.runs(), "8 секунд молчания — ещё держит");
    // сторож релея тем временем спрашивает о своём каждые несколько секунд: это не сердцебиение связи
    let mut asked = Instant::now();
    eventually("сердцебиения нет — отпустил", Duration::from_secs(6), || {
        if asked.elapsed() >= Duration::from_secs(1) {
            guard.keep().unwrap();
            asked = Instant::now();
        }
        d.runs()
    });
    let after = started.elapsed();
    assert!(after > Duration::from_secs(9) && after < Duration::from_secs(13), "{after:?}");
    assert_eq!(freezer.freeze().len(), 1, "с новой просьбой замораживает снова");
    assert!(!d.runs());
}

mod session {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, SendMessageW};

    /// Окно своего сторожа: по классу и его номеру.
    pub fn window_of(class: &str, pid: u32) -> Option<HWND> {
        let class = HSTRING::from(class);
        let mut last = None;
        // SAFETY: только поиск окон
        unsafe {
            while let Ok(found) = FindWindowExW(None, last, &class, None) {
                let mut owner = 0;
                GetWindowThreadProcessId(found, Some(&mut owner));
                if owner == pid {
                    return Some(found);
                }
                last = Some(found);
            }
        }
        None
    }

    pub fn send(window: HWND, message: u32, wparam: usize) -> isize {
        // SAFETY: сообщение без указателей окну своего же сторожа
        unsafe { SendMessageW(window, message, Some(WPARAM(wparam)), Some(LPARAM(0))) }.0
    }
}

#[test]
fn the_session_end_question_thaws_first() {
    use windows::Win32::UI::WindowsAndMessaging::{WM_ENDSESSION, WM_QUERYENDSESSION};
    let folder = Folder::new();
    let d = folder.dummy("app/a.exe");
    let guard = client();
    let freezer = freezer(&guard, &folder);
    freezer.freeze();
    let pid = guard.pid().unwrap();
    let mut window = None;
    eventually("окно сторожа", Duration::from_secs(3), || {
        window = session::window_of(GUARD_WINDOW, pid);
        window.is_some()
    });
    let window = window.unwrap();
    assert_eq!(session::send(window, WM_QUERYENDSESSION, 0), 1, "выходу не мешаем");
    assert!(d.runs(), "к ответу всё уже разморожено");
    assert!(freezer.freeze().is_empty() && d.runs(), "пока сеанс кончается, не замораживаем");
    session::send(window, WM_ENDSESSION, 0);
    assert_eq!(freezer.freeze().len(), 1, "выход отменили");
    assert!(!d.runs());
}

// ---------- подставная AIRoute: что делает сторож, когда программы не стало ----------

const HOST_GUARD: &str = "AIROUTE_TEST_GUARD";
const HOST_TARGETS: &str = "AIROUTE_TEST_TARGETS";

/// Подставная AIRoute: запускает сторожа, просит замораживать каждые две секунды и ждёт, что с ней сделают.
#[test]
#[ignore = "не проверка: так работает подставная AIRoute"]
fn app_body() {
    let (Some(exe), Some(targets)) = (std::env::var_os(HOST_GUARD), std::env::var_os(HOST_TARGETS)) else { return };
    let home = PathBuf::from(std::env::var_os("AIROUTE_HOME").unwrap());
    let guard = Arc::new(GuardClient::new(exe.into(), vec!["restarted_body".into(), "--ignored".into(), "--test-threads=1".into()]));
    let images = vec![format!(r"{}\app\**", PathBuf::from(targets).display())];
    let rules = Rules { products: vec![Product { id: "claude".into(), name: "Claude".into(), images, ..Product::default() }], keep: vec![] };
    let freezer = WindowsFreezer::new(guard.clone(), move || rules.clone(), |_| {});
    // настоящая программа называет сторожу порт релея
    guard.set_port(std::fs::read_to_string(home.join("port")).unwrap().parse().unwrap());
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let frozen = freezer.freeze();
        let ready = format!("{} {}", guard.pid().unwrap_or(0), frozen.first().map_or(0, |f| f.processes));
        std::fs::write(home.join("ready"), ready).unwrap();
        for _ in 0..200 {
            if home.join("quit").exists() {
                guard.dismiss();
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Так подставную AIRoute запускает сторож после сбоя: забирает порт у него и отмечается.
#[test]
#[ignore = "не проверка: так работает перезапущенная подставная AIRoute"]
fn restarted_body() {
    let (Some(_), Some(home)) = (std::env::var_os(HOST_GUARD), std::env::var_os("AIROUTE_HOME")) else { return };
    let home = PathBuf::from(home);
    let port: u16 = std::fs::read_to_string(home.join("port")).unwrap().parse().unwrap();
    let asked = home.join("announced").exists().then(|| request_quit(port, "secret"));
    std::fs::write(home.join("restarted"), format!("{asked:?}")).unwrap();
}

struct Host {
    child: Child,
    home: PathBuf,
    guard: Watched,
    guard_pid: u32,
    port: u16,
    target: Dummy,
    folder: Folder,
}

impl Host {
    /// `announced` — «указывает ли Windows на PAC» подставной программы.
    fn start(announced: bool) -> Host {
        Host::with_guard(announced, Path::new(GUARD), Folder::new())
    }

    fn with_guard(announced: bool, guard: &Path, folder: Folder) -> Host {
        fenced();
        let target = folder.dummy("app/a.exe");
        let home = folder.path().join("home");
        std::fs::create_dir_all(home.join("AIRoute")).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        std::fs::write(home.join("AIRoute").join("config.json"), format!(r#"{{"relay_port":{port},"token":"secret"}}"#)).unwrap();
        std::fs::write(home.join("port"), port.to_string()).unwrap();
        if announced {
            std::fs::write(home.join("announced"), "").unwrap();
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["app_body", "--ignored", "--test-threads=1"])
            .env("AIROUTE_HOME", &home)
            .env(HOST_GUARD, guard)
            .env(HOST_TARGETS, folder.path())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut guard_pid = 0;
        eventually("подставная AIRoute заморозила", Duration::from_secs(60), || {
            let text = std::fs::read_to_string(home.join("ready")).unwrap_or_default();
            let mut numbers = text.split(' ').filter_map(|n| n.parse::<u32>().ok());
            guard_pid = numbers.next().unwrap_or(0);
            numbers.next() == Some(1)
        });
        let guard = Watched::open(guard_pid).unwrap();
        assert!(!target.runs());
        Host { child, home, guard, guard_pid, port, target, folder }
    }

    /// Завершает подставную AIRoute с этим кодом выхода: так выглядят и сбой, и «Снять задачу».
    fn end(&mut self, code: u32) {
        use windows::Win32::Foundation::HANDLE;
        windows::core::link!("kernel32.dll" "system" fn TerminateProcess(process: HANDLE, code: u32) -> i32);
        // SAFETY: описатель своего же дочернего процесса
        assert_ne!(unsafe { TerminateProcess(HANDLE(self.child.as_raw_handle()), code) }, 0);
        let _ = self.child.wait();
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.home.join("AIRoute").join("service.log")).unwrap_or_default()
    }

    /// Сторож ушёл сам.
    fn guard_left(&self) -> bool {
        self.guard.ends_within(Duration::from_secs(8))
    }

    fn get(&self, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        let _ = s.read_to_string(&mut reply);
        reply
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(self.home.join("announced"));
        // ничего от этой проверки не остаётся работать
        if !self.guard.ends_within(Duration::from_secs(3)) {
            self.guard.kill();
        }
        let _ = &self.folder;
    }
}

#[test]
fn ended_by_a_person_is_thawed_and_not_started_again() {
    let mut host = Host::start(false);
    host.end(1);
    let thawed = eventually("разморожено", Duration::from_secs(3), || host.target.runs());
    println!("разморозка после «Снять задачу»: {thawed:?}");
    assert!(host.guard_left());
    assert!(!host.home.join("restarted").exists(), "{}", host.log());
    assert!(host.log().contains("код выхода 0x00000001"), "{}", host.log());
}

#[test]
fn crashed_is_thawed_and_started_again() {
    let mut host = Host::start(false);
    host.end(0xC000_0005);
    eventually("разморожено", Duration::from_secs(3), || host.target.runs());
    eventually("запущена снова", Duration::from_secs(10), || host.home.join("restarted").exists());
    assert!(host.log().contains("запускаю снова"), "{}", host.log());
    assert!(host.guard_left());
}

#[test]
fn a_clean_exit_leaves_nothing_behind() {
    let mut host = Host::start(false);
    std::fs::write(host.home.join("quit"), "").unwrap();
    assert!(host.child.wait().unwrap().success());
    assert!(host.target.runs());
    assert!(host.guard_left());
    assert!(!host.home.join("restarted").exists() && !host.log().contains("без прощания"), "{}", host.log());
}

#[test]
fn while_windows_points_at_it_the_guard_serves_the_pac_and_refuses() {
    let mut host = Host::start(true);
    host.end(1);
    eventually("сторож отдаёт PAC", Duration::from_secs(5), || guard_serves(host.port));
    assert!(host.target.runs());
    assert!(host.get("GET /proxy.pac HTTP/1.1\r\n\r\n").contains("FindProxyForURL"));
    assert!(host.get("CONNECT claude.ai:443 HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 502 "));
    assert!(!host.home.join("restarted").exists(), "сняли нарочно: не запускаем");
    std::fs::remove_file(host.home.join("announced")).unwrap();
    assert!(host.guard_left(), "PAC больше не наш: сторож ушёл");
}

/// Обновление с защитой: программа прощается, не возвращая настроек, и порт сразу занимает сторож.
#[test]
fn a_program_that_says_goodbye_while_windows_points_at_it_is_stood_in_for() {
    let mut host = Host::start(true);
    std::fs::write(host.home.join("quit"), "").unwrap();
    assert!(host.child.wait().unwrap().success());
    eventually("сторож отдаёт PAC", Duration::from_secs(5), || guard_serves(host.port));
    assert!(host.target.runs());
    assert!(host.get("CONNECT claude.ai:443 HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 502 "));
    assert!(!host.home.join("restarted").exists(), "попрощалась сама: не запускаем");
    assert!(request_quit(host.port, "secret"), "новая копия забирает порт");
    assert!(host.guard_left());
}

/// Настройки после сбоя могут не читаться: порт сторож знает со слов программы.
#[test]
fn a_damaged_config_does_not_leave_the_pac_unserved() {
    let mut host = Host::start(true);
    std::fs::write(host.home.join("AIRoute").join("config.json"), "{повреждён").unwrap();
    host.end(1);
    eventually("сторож отдаёт PAC", Duration::from_secs(5), || guard_serves(host.port));
}

#[test]
fn after_a_crash_the_new_copy_takes_the_port_back() {
    let mut host = Host::start(true);
    host.end(101);
    eventually("запущена снова", Duration::from_secs(10), || host.home.join("restarted").exists());
    eventually("отметка дописана", Duration::from_secs(1), || !std::fs::read_to_string(host.home.join("restarted")).unwrap_or_default().is_empty());
    assert_eq!(std::fs::read_to_string(host.home.join("restarted")).unwrap(), "Some(true)", "{}", host.log());
    assert!(host.guard_left(), "отдав порт, сторож уходит");
}

/// AIRoute и сторож сняты разом: разморозить некому, это делает Windows.
#[test]
fn killed_together_with_the_guard_is_still_thawed() {
    let mut host = Host::start(false);
    let _ = Command::new("taskkill").args(["/F", "/PID", &host.guard_pid.to_string(), "/PID", &host.child.id().to_string()]).output().unwrap();
    let _ = host.child.wait();
    eventually("Windows разморозила сама", Duration::from_secs(2), || host.target.runs());
}

/// `CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true cargo test --release -p airoute --test guard -- --ignored timings --nocapture`
#[test]
#[ignore = "замер времени"]
fn timings() {
    for count in [1usize, 10, 30] {
        let folder = Folder::new();
        let dummies: Vec<Dummy> = (0..count).map(|i| folder.dummy(&format!("app/{i}.exe"))).collect();
        let guard = client();
        let started = Instant::now();
        guard.keep().unwrap();
        let start = started.elapsed();
        let (mut first, mut again, mut thaw) = (vec![], vec![], vec![]);
        for _ in 0..15 {
            let t = Instant::now();
            assert_eq!(guard.freeze(rules(&folder)).unwrap().frozen[0].2, count);
            first.push(t.elapsed());
            let t = Instant::now();
            guard.freeze(rules(&folder)).unwrap();
            again.push(t.elapsed());
            let t = Instant::now();
            assert_eq!(guard.thaw(), count);
            thaw.push(t.elapsed());
        }
        let shown = |mut v: Vec<Duration>| {
            v.sort_unstable();
            format!("{:.1} / {:.1}", v[v.len() / 2].as_secs_f64() * 1e3, v[v.len() - 1].as_secs_f64() * 1e3)
        };
        println!("процессов {count}: запуск сторожа {:.0} мс; медиана/максимум, мс: заморозка {}, повторная {}, разморозка {}", start.as_secs_f64() * 1e3, shown(first), shown(again), shown(thaw));
        if count == 30 {
            guard.freeze(rules(&folder)).unwrap();
            std::thread::sleep(Duration::from_secs(3));
            let ask = format!("$p = Get-Process -Id {}; '{{0}} {{1}} {{2}}' -f $p.WorkingSet64, $p.PrivateMemorySize64, $p.TotalProcessorTime.TotalMilliseconds", guard.pid().unwrap());
            let text = |_: ()| String::from_utf8_lossy(&Command::new("powershell").args(["-NoProfile", "-Command", &ask]).output().unwrap().stdout).into_owned();
            let before = text(());
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_secs(2));
                guard.freeze(rules(&folder)).unwrap();
            }
            println!("сторож с 30 замороженными (рабочий набор, частная память, мс процессора): {} -> {}за {:?}", before.trim(), text(()), t.elapsed());
        }
        drop(dummies);
    }
}

/// Установщик переименовывает работающего сторожа. Переименованный не запускает программу посреди замены файлов.
#[test]
fn a_guard_renamed_by_the_installer_does_not_start_the_program_again() {
    let folder = Folder::new();
    let guard = folder.path().join("airoute-guard.exe");
    std::fs::copy(GUARD, &guard).unwrap();
    let mut host = Host::with_guard(false, &guard, folder);
    std::fs::rename(&guard, guard.with_extension("old")).unwrap();
    host.end(0xC000_0005);
    eventually("разморожено", Duration::from_secs(3), || host.target.runs());
    assert!(host.guard_left(), "сторож ушёл");
    assert!(!host.home.join("restarted").exists(), "{}", host.log());
}
