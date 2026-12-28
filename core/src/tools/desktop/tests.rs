//! Установка программ с окнами с поддельным сервером издателя и поддельным компьютером (из проверок install):
//! ничего не ставится и не запускается, всё во временных папках.

use super::*;
use crate::tools::install::tests::{nothing_left, run, serve, setup, Answer, Fake};
use crate::tools::install::{install, Cancel, CANCELLED};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const PACKAGE: &[u8] = b"fake package, long enough to be counted in percent";
const SIGNER: &str = "Publisher";

static FAKE: [Program; 3] = [
    fake(AppId::Claude, Source::Direct(["http://vendor.test/claude/redirect", "http://vendor.test/claude/redirect-arm"]), "http://files.test/claude/", Kind::Msix),
    fake(
        AppId::Antigravity,
        Source::Page { url: "http://vendor.test/download/", ends: ["/windows-x64/A.exe", "/windows-arm/A.exe"] },
        "http://files.test/hub/",
        Kind::Exe(&["/S"]),
    ),
    fake(AppId::Cursor, Source::Json(["http://vendor.test/api?x64", "http://vendor.test/api?arm64"]), "http://files.test/cursor/", Kind::Exe(&["/VERYSILENT"])),
];

const fn fake(app: AppId, source: Source, from: &'static str, kind: Kind) -> Program {
    Program { app, source, from, signer: SIGNER, space: 2_000_000_000, size_mb: 1, kind, page: "http://vendor.test/page" }
}

fn routes() -> Vec<(&'static str, Answer)> {
    let page = r#"<a href="http://files.test/ide/windows-x64/A.exe">IDE</a> <a href="http://files.test/hub/1/windows-arm/A.exe">arm</a>
                  <a href="http://files.test/hub/1/windows-x64/A.exe">x64</a>"#;
    vec![
        ("http://vendor.test/claude/redirect", Answer::Redirect("http://files.test/claude/app.msix")),
        ("http://files.test/claude/app.msix", Answer::Body(PACKAGE.to_vec())),
        ("http://vendor.test/download/", Answer::Body(page.into())),
        ("http://files.test/hub/1/windows-x64/A.exe", Answer::Body(PACKAGE.to_vec())),
        ("http://files.test/hub/1/windows-arm/A.exe", Answer::Body(b"arm".to_vec())),
        ("http://vendor.test/api?x64", Answer::Body(br#"{"downloadUrl":"http://files.test/cursor/setup.exe","version":"1"}"#.to_vec())),
        ("http://files.test/cursor/setup.exe", Answer::Body(PACKAGE.to_vec())),
    ]
}

fn replaced(url: &str, answer: Answer) -> Vec<(&'static str, Answer)> {
    let mut routes = routes();
    routes.iter_mut().filter(|r| r.0 == url).for_each(|r| r.1 = answer.clone());
    routes
}

fn fake_setup(root: &Path, proxy: &str) -> Setup {
    Setup { apps: &FAKE, ..setup(root, proxy) }
}

/// Установщик, который сразу кончается с этим кодом; при нуле программа появляется на компьютере.
fn ends(code: i32) -> Fake {
    let present = Arc::new(AtomicBool::new(false));
    let seen = present.clone();
    let machine = Fake::new(SIGNER, move |_, _| {
        seen.store(code == 0, Ordering::SeqCst);
        (vec![], Some(code))
    });
    Fake { present, ..machine }
}

/// Как `ends(0)`, но сначала проверяет, что и как запускают.
fn installs(check: impl Fn(&Run) + Send + 'static) -> Fake {
    let present = Arc::new(AtomicBool::new(false));
    let seen = present.clone();
    let machine = Fake::new(SIGNER, move |_, run| {
        check(run);
        seen.store(true, Ordering::SeqCst);
        (vec![], Some(0))
    });
    Fake { present, ..machine }
}

/// Путь пакета из команды PowerShell.
fn package_in(run: &Run) -> PathBuf {
    let script = run.args.last().unwrap();
    script.split("-Path '").nth(1).and_then(|rest| rest.split('\'').next()).map(PathBuf::from).expect("путь пакета в команде")
}

#[tokio::test]
async fn a_package_is_checked_held_and_installed_with_elevation() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(routes());
    let setup = fake_setup(dir.path(), &server.proxy);
    let powershell = powershell(&setup.system_root);
    let machine = installs(move |run| {
        assert!(run.elevated && run.env.is_empty());
        assert_eq!(run.program, powershell);
        assert_eq!(run.args[..4], ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]);
        let package = package_in(run);
        assert_eq!(std::fs::read(&package).unwrap(), PACKAGE, "ставится ровно скачанный файл");
        // подменить проверенный файл нельзя
        if cfg!(windows) {
            assert!(std::fs::write(&package, b"evil").is_err());
            assert!(std::fs::remove_file(&package).is_err());
            assert!(std::fs::rename(&package, package.with_extension("old")).is_err());
        }
    });
    let (done, seen) = run(AppId::Claude, &setup, &machine).await;
    assert_eq!(done, Ok(None));
    let seen = seen.lock().unwrap();
    assert_eq!((seen.first(), seen.last()), (Some(&(Stage::Prepare, None)), Some(&(Stage::Install, None))));
    assert!(seen.contains(&(Stage::Download, Some(100))));
    assert_eq!(*server.asked.lock().unwrap(), ["GET http://vendor.test/claude/redirect", "GET http://files.test/claude/app.msix"]);
    assert!(nothing_left(&setup));
}

/// Файл, который держат открытым только на чтение, всё равно запускается.
#[cfg(windows)]
#[test]
fn a_held_program_still_starts() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("hostname.exe");
    std::fs::copy(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("hostname.exe"), &copy).unwrap();
    let _held = hold(&copy).unwrap();
    assert!(std::process::Command::new(&copy).output().unwrap().status.success());
}

#[tokio::test]
async fn installers_get_silent_switches_and_the_proxy() {
    for (app, arm64, args, asked) in [
        (AppId::Antigravity, false, "/S", "GET http://files.test/hub/1/windows-x64/A.exe"),
        (AppId::Antigravity, true, "/S", "GET http://files.test/hub/1/windows-arm/A.exe"),
        (AppId::Cursor, false, "/VERYSILENT", "GET http://files.test/cursor/setup.exe"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let server = serve(routes());
        let setup = Setup { arm64, ..fake_setup(dir.path(), &server.proxy) };
        let proxy = server.proxy.clone();
        let machine = installs(move |run| {
            assert!(!run.elevated && run.program.ends_with("setup.exe"));
            assert_eq!(run.args, [args]);
            assert!(run.env.contains(&("HTTPS_PROXY", proxy.clone())));
        });
        let (done, _) = run(app, &setup, &machine).await;
        assert_eq!(done, Ok(None), "{app:?}");
        assert_eq!(server.asked.lock().unwrap().last().map(String::as_str), Some(asked));
        assert!(nothing_left(&setup));
    }
}

#[tokio::test]
async fn only_the_publisher_server_may_send_the_file() {
    let foreign: [(AppId, &str, Answer, usize); 3] = [
        (AppId::Claude, "http://vendor.test/claude/redirect", Answer::Redirect("http://files.test.example/claude/app.msix"), 2),
        (AppId::Cursor, "http://vendor.test/api?x64", Answer::Body(br#"{"downloadUrl":"http://other.test/cursor/setup.exe"}"#.to_vec()), 1),
        (AppId::Antigravity, "http://vendor.test/download/", Answer::Body(b"<a href='http://other.test/hub/windows-x64/A.exe'>".to_vec()), 1),
    ];
    for (app, url, answer, requests) in foreign {
        let dir = tempfile::tempdir().unwrap();
        let mut all = replaced(url, answer);
        all.push(("http://files.test.example/claude/app.msix", Answer::Body(PACKAGE.to_vec())));
        let server = serve(all);
        let setup = fake_setup(dir.path(), &server.proxy);
        let machine = ends(0);
        let error = run(app, &setup, &machine).await.0.unwrap_err();
        assert!(error.contains(ELSEWHERE) || error.contains(BAD_ANSWER), "{app:?}: {error}");
        assert_eq!((*machine.started.lock().unwrap(), server.asked.lock().unwrap().len()), (0, requests), "{app:?}");
        assert!(nothing_left(&setup));
    }
}

#[tokio::test]
async fn every_failure_says_what_to_do_and_leaves_nothing_behind() {
    let cases: Vec<(&str, AppId, Fake, &str)> = vec![
        ("без прав администратора", AppId::Claude, Fake { elevates: false, ..ends(0) }, NEEDS_ADMIN),
        ("чужая подпись", AppId::Claude, Fake { signer: Ok("Somebody Else".into()), ..ends(0) }, "Подпись скачанного файла"),
        ("мало места", AppId::Claude, Fake { free: 1000, ..ends(0) }, "нужно около 2 ГБ"),
        ("отказ в окне Windows", AppId::Claude, ends(1223), REFUSED),
        ("программа открыта", AppId::Claude, ends(0x8007_3D02_u32 as i32), "Закройте её"),
        ("прочий код Windows", AppId::Claude, ends(0x8007_3CF9_u32 as i32), "0x80073CF9"),
        ("установщик с ошибкой", AppId::Cursor, ends(2), "с кодом 2"),
        ("программа не появилась", AppId::Cursor, Fake::new(SIGNER, |_, _| (vec![], Some(0))), NOT_THERE),
    ];
    for (name, app, machine, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let server = serve(routes());
        let setup = fake_setup(dir.path(), &server.proxy);
        let error = run(app, &setup, &machine).await.0.unwrap_err();
        let title = crate::tools::name(app.into());
        assert!(error.starts_with(&format!("Не удалось установить {title}. ")) && error.contains(expected), "{name}: {error}");
        assert!(nothing_left(&setup), "{name}");
        if !machine.elevates {
            assert!(server.asked.lock().unwrap().is_empty(), "качать незачем");
        }
    }
}

#[tokio::test]
async fn cancel_stops_a_download_but_not_a_running_installer() {
    for installing in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let answer = if installing { Answer::Body(PACKAGE.to_vec()) } else { Answer::Stall(PACKAGE.to_vec()) };
        let server = serve(replaced("http://files.test/cursor/setup.exe", answer));
        let setup = fake_setup(dir.path(), &server.proxy);
        let cancel = Cancel::default();
        let present = Arc::new(AtomicBool::new(false));
        let (pressed, seen) = (cancel.clone(), present.clone());
        let machine = Fake::new(SIGNER, move |tick, _| {
            pressed.cancel();
            seen.store(tick == 3, Ordering::SeqCst);
            (vec![], (tick == 3).then_some(0))
        });
        let machine = Fake { present, ..machine };
        let pressed = cancel.clone();
        let progress = move |stage, percent: Option<u8>| {
            if !installing && stage == Stage::Download && percent.is_some_and(|p| p > 0) {
                pressed.cancel();
            }
        };
        let done = install(AppId::Cursor.into(), &setup, &machine, &progress, &cancel).await;
        assert_eq!(done, if installing { Ok(None) } else { Err(CANCELLED.into()) });
        assert_eq!(*machine.started.lock().unwrap(), usize::from(installing));
        assert!(nothing_left(&setup));
    }
}

#[tokio::test]
async fn installers_run_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(routes());
    let first = fake_setup(&dir.path().join("a"), &server.proxy);
    let second = Setup { turn: first.turn.clone(), ..fake_setup(&dir.path().join("b"), &server.proxy) };
    let order = Arc::new(Mutex::new(Vec::new()));
    let waiting = Arc::new(AtomicBool::new(false));
    // первый установщик не кончается, пока второй не встанет в очередь
    let (log, queued, present) = (order.clone(), waiting.clone(), Arc::new(AtomicBool::new(false)));
    let seen = present.clone();
    let slow = Fake::new(SIGNER, move |tick, _| {
        if tick == 0 {
            log.lock().unwrap().push("first");
        }
        let done = queued.load(Ordering::SeqCst);
        if done {
            seen.store(true, Ordering::SeqCst);
            log.lock().unwrap().push("first ended");
        }
        (vec![], done.then_some(0))
    });
    let slow = Fake { present, ..slow };
    let log = order.clone();
    let quick = installs(move |_| log.lock().unwrap().push("second"));
    let one = run(AppId::Cursor, &first, &slow);
    let two = async {
        // второй начинает, когда установщик первого уже работает
        while order.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let progress = |stage, _| {
            if stage == Stage::Wait {
                waiting.store(true, Ordering::SeqCst);
            }
        };
        install(AppId::Antigravity.into(), &second, &quick, &progress, &Cancel::default()).await
    };
    let (one, two) = tokio::join!(one, two);
    assert_eq!((one.0, two), (Ok(None), Ok(None)));
    assert_eq!(*order.lock().unwrap(), ["first", "first ended", "second"]);
}

#[test]
fn every_publisher_address_is_https() {
    for p in &PROGRAMS {
        assert!(p.from.starts_with("https://") && p.from.ends_with('/'), "{}", p.from);
        let urls = match p.source {
            Source::Direct(urls) | Source::Json(urls) => urls,
            Source::Page { url, .. } => [url, url],
        };
        assert!(urls.iter().all(|u| u.starts_with("https://")), "{urls:?}");
    }
    let ways = |can| PROGRAMS.iter().map(|p| p.offer(can).way).collect::<Vec<_>>();
    let store = PROGRAMS.iter().map(|p| p.offer(true).store).collect::<Vec<_>>();
    if cfg!(target_os = "macos") {
        assert_eq!(ways(true), [Way::Page; 4]);
        assert_eq!(store, [false; 4]);
        return;
    }
    assert_eq!(ways(true), [Way::AsksWindows, Way::AsksWindows, Way::Direct, Way::Direct]);
    assert_eq!(ways(false), [Way::Page, Way::Page, Way::Direct, Way::Direct]);
    assert_eq!(store, [false, true, false, false]);
}

#[test]
fn a_quote_in_the_path_stays_inside_the_string() {
    let script = add_package(Path::new(r"C:\Users\O'Neil’s\setup.msix"));
    assert!(script.contains(r"-Path 'C:\Users\O''Neil’’s\setup.msix' "), "{script}");
}
