//! Сторож macOS целиком: настоящий airoute-guard, подставные программы и подставная AIRoute. Замораживаются и
//! снимаются только свои потомки из временных папок `airoute-test-…`; настройки системы подменены (`fake-system`).
#![cfg(target_os = "macos")]

mod freeze {
    pub use airoute_core::freeze::macos;
}

use airoute_core::freeze::rules::{Product, Rules};
use airoute_core::freeze::{crash_marker, macos, GuardClient, GuardFreezer};
use airoute_core::link::Freeze;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Подставные программы — те же, что в проверках ядра.
#[allow(dead_code)]
#[path = "../../core/src/freeze/testing_mac.rs"]
mod dummies;
use dummies::{Dummy, Folder};

const GUARD: &str = env!("CARGO_BIN_EXE_airoute-guard");
/// Папка подставных программ для копии проверки, играющей роль AIRoute.
const APP: &str = "AIROUTE_TEST_APP";

/// Предохранители сторожа есть лишь в сборке с проверками; его файлы — во временной папке.
fn test_home() -> &'static Path {
    if cfg!(not(debug_assertions)) {
        panic!("только с debug_assertions: без этого у сторожа нет предохранителей");
    }
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        // копия-«программа» берёт папку, переданную ей
        if std::env::var_os(APP).is_some() {
            return std::env::var_os("AIROUTE_HOME").expect("AIROUTE_HOME").into();
        }
        let dir = tempfile::Builder::new().prefix("airoute-test-home-").tempdir().unwrap().keep();
        std::env::set_var("AIROUTE_HOME", &dir);
        dir
    })
}

fn rules(folder: &Path) -> Rules {
    let images = vec![format!("{}/app/**", folder.display())];
    Rules { products: vec![Product { id: "claude".into(), name: "Claude".into(), images, ..Product::default() }], keep: vec![] }
}

fn client(restart: &[&str]) -> Arc<GuardClient> {
    test_home();
    Arc::new(GuardClient::new(GUARD.into(), restart.iter().map(|s| s.to_string()).collect()))
}

fn freezer(guard: &Arc<GuardClient>, folder: &Path) -> GuardFreezer {
    let rules = rules(folder);
    GuardFreezer::new(guard.clone(), move || rules.clone(), |line| println!("{line}"))
}

fn eventually(what: &str, wait: Duration, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < wait, "не дождались: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `kill -9` по номеру своего потомка.
fn kill9(pid: u32) {
    assert!(pid > 1);
    // SAFETY: номер положительный
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0, "kill {pid}");
}

fn deadman_of(guard: u32) -> u32 {
    let found = macos::table().into_iter().find(|p| p.parent == guard && macos::argv(p.pid).is_some_and(|a| a.iter().any(|a| a == "--deadman")));
    found.expect("«мертвая рука» запущена до первой заморозки").pid
}

/// Копия проверки в роли AIRoute: замораживает и ждёт, пока её снимут.
#[test]
fn app_body() {
    let Some(folder) = std::env::var_os(APP).map(PathBuf::from) else { return };
    // следующий запуск после гибели всех: только поднимается
    if folder.join("recover-only").exists() {
        client(&[]);
        return;
    }
    let guard = client(&["restarted_body", "--exact", "--nocapture"]);
    let freezer = freezer(&guard, &folder);
    assert!(!freezer.freeze().is_empty());
    if folder.join("crash").exists() {
        std::fs::write(crash_marker(), b"").unwrap();
    }
    std::fs::write(folder.join("guard.tmp"), guard.pid().unwrap().to_string()).unwrap();
    std::fs::rename(folder.join("guard.tmp"), folder.join("guard")).unwrap();
    // не дождавшись, уходит сама
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn restarted_body() {
    if let Some(folder) = std::env::var_os(APP).map(PathBuf::from) {
        std::fs::write(folder.join("restarted"), b"").unwrap();
    }
}

struct App {
    child: Child,
    guard: u32,
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Копия проверки в роли AIRoute. Папка настроек у каждой своя: чужие запуски не подберут её записи и отметки.
fn app_command(folder: &Folder) -> Command {
    test_home();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["app_body", "--exact", "--nocapture"]).env(APP, folder.path()).env("AIROUTE_HOME", folder.path().join("home")).stdin(Stdio::null());
    command
}

fn start_app(folder: &Folder) -> App {
    let child = app_command(folder).spawn().unwrap();
    let mut app = App { child, guard: 0 };
    eventually("копия заморозила", Duration::from_secs(40), || folder.path().join("guard").exists());
    app.guard = std::fs::read_to_string(folder.path().join("guard")).unwrap().parse().unwrap();
    app
}

fn gone(pid: u32) -> bool {
    macos::info(pid).is_none()
}

fn frozen_pair(folder: &Folder) -> (Dummy, Dummy) {
    (folder.dummy("app/a"), folder.dummy("other/a"))
}

#[test]
fn freezes_through_the_guard_and_thaws_when_asked() {
    let folder = Folder::new();
    let (a, other) = frozen_pair(&folder);
    let guard = client(&[]);
    let freezer = freezer(&guard, folder.path());
    assert_eq!(freezer.freeze().iter().map(|v| v.processes).sum::<usize>(), 1);
    assert!(!a.runs() && other.runs());
    let late = folder.dummy_without_waiting("app/late");
    eventually("новая программа заморожена", Duration::from_secs(5), || macos::info(late.pid()).is_some_and(|p| p.stopped));
    assert_eq!(freezer.thaw(), 2);
    assert!(a.runs() && late.runs());
    let pid = guard.pid().unwrap();
    freezer.freeze();
    assert!(!a.runs());
    guard.dismiss();
    assert!(a.runs());
    eventually("сторож ушёл", Duration::from_secs(5), || gone(pid));
}

#[test]
fn killing_the_app_thaws() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let mut app = start_app(&folder);
    assert!(!a.runs());
    app.child.kill().unwrap();
    app.child.wait().unwrap();
    eventually("разморожена", Duration::from_secs(5), || a.runs());
    eventually("сторож ушёл", Duration::from_secs(10), || gone(app.guard));
    assert!(!folder.path().join("restarted").exists(), "снятую человеком заново не запускают");
}

#[test]
fn killing_the_guard_thaws_even_if_the_app_never_notices() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let app = start_app(&folder);
    assert!(!a.runs());
    // копия спит и к сторожу не обратится: отпускает «мертвая рука»
    let hand = deadman_of(app.guard);
    kill9(app.guard);
    eventually("разморожена", Duration::from_secs(5), || a.runs());
    eventually("рука ушла", Duration::from_secs(5), || gone(hand));
}

#[test]
fn killing_both_the_app_and_the_guard_thaws() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let mut app = start_app(&folder);
    assert!(!a.runs());
    kill9(app.child.id());
    kill9(app.guard);
    app.child.wait().unwrap();
    eventually("разморожена", Duration::from_secs(5), || a.runs());
}

/// Погибли все трое: остановленное стоит, пока программу не запустят снова.
#[test]
fn the_next_start_thaws_what_everyone_left_behind() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let mut app = start_app(&folder);
    let hand = deadman_of(app.guard);
    kill9(hand);
    kill9(app.child.id());
    kill9(app.guard);
    app.child.wait().unwrap();
    eventually("сторож умер", Duration::from_secs(5), || gone(app.guard));
    let book = folder.path().join("home/AIRoute").join(format!("frozen-{}.json", app.guard));
    assert!(!a.runs() && book.exists(), "отпустить некому");
    std::fs::write(folder.path().join("recover-only"), b"").unwrap();
    assert!(app_command(&folder).status().unwrap().success());
    assert!(!book.exists());
    eventually("разморожена", Duration::from_secs(5), || a.runs());
}

/// Зависший сторож (его самого остановили): программа снимает его и отпускает замороженное.
#[test]
fn a_hung_guard_is_replaced_and_what_it_held_is_released() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let guard = client(&[]);
    let freezer = freezer(&guard, folder.path());
    freezer.freeze();
    let pid = guard.pid().unwrap();
    // SAFETY: свой сторож
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGSTOP) }, 0);
    freezer.thaw();
    eventually("разморожена", Duration::from_secs(5), || a.runs());
    eventually("зависший снят", Duration::from_secs(5), || gone(pid));
    guard.dismiss();
}

#[test]
fn sigterm_to_the_guard_thaws_first() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    let app = start_app(&folder);
    let hand = deadman_of(app.guard);
    // без «руки»: отпускает сам сторож
    kill9(hand);
    // SAFETY: сторож своей копии
    assert_eq!(unsafe { libc::kill(app.guard as i32, libc::SIGTERM) }, 0);
    eventually("разморожена", Duration::from_secs(5), || a.runs());
    eventually("сторож ушёл", Duration::from_secs(5), || gone(app.guard));
}

#[test]
fn a_crash_marker_brings_the_app_back() {
    let folder = Folder::new();
    let (a, _other) = frozen_pair(&folder);
    std::fs::write(folder.path().join("crash"), b"").unwrap();
    let mut app = start_app(&folder);
    app.child.kill().unwrap();
    app.child.wait().unwrap();
    eventually("разморожена", Duration::from_secs(5), || a.runs());
    eventually("запущена снова", Duration::from_secs(20), || folder.path().join("restarted").exists());
}
