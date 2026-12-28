//! Запуск и закрытие программ (WP3).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;

use super::discover::install_dirs;
use super::process::main_exe;
use crate::freeze::macos;
use crate::freeze::safety::{Proc, Shield};
use crate::platform::{KnownApp, APPS};

/// Столько программа может закрываться сама, пока её не завершат.
const CLOSE_WAIT: Duration = Duration::from_secs(5);
/// Столько даётся после SIGTERM.
const TERM_WAIT: Duration = Duration::from_secs(1);

fn known(id: &str) -> Result<&'static KnownApp, String> {
    APPS.iter().find(|a| a.id == id).ok_or_else(|| format!("неизвестная программа: {id}"))
}

/// Свои процессы внутри этих пакетов, вместе с помощниками и вложенными программами.
fn inside(bundles: &[PathBuf]) -> Vec<Proc> {
    let me = macos::uid();
    let dirs: Vec<PathBuf> = bundles.iter().map(|b| std::fs::canonicalize(b).unwrap_or_else(|_| b.clone()).join("Contents")).collect();
    macos::table().into_iter().filter(|p| p.uid == me && dirs.iter().any(|d| Path::new(&p.image).starts_with(d))).collect()
}

fn gone_within(wait: Duration, mut left: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while left() {
        if started.elapsed() >= wait {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Просит окно закрыться так же, как «Завершить» в Dock: разрешение на автоматизацию не нужно.
fn ask_to_quit(p: &Proc) {
    if !macos::allowed(&p.image) {
        return;
    }
    let Ok(pid) = i32::try_from(p.pid) else { return };
    autoreleasepool(|_| {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            app.terminate();
        }
    });
}

/// Вежливо, потом SIGTERM, потом SIGKILL тем, кто остался.
fn close(bundles: &[PathBuf], polite: Duration, shield: &Shield, ask: impl Fn(&Proc)) -> Result<(), String> {
    let processes = inside(bundles);
    if processes.is_empty() {
        return Ok(());
    }
    // закрыть программу, из которой запущены мы сами (например сеанс Claude Code), нельзя
    if processes.iter().any(|p| shield.covers(p)) {
        return Err("AIRoute запущена из этой программы: закройте её сами".into());
    }
    let mains: Vec<PathBuf> = bundles.iter().filter_map(|b| main_exe(b)).collect();
    let windows: Vec<&Proc> = processes.iter().filter(|p| mains.iter().any(|m| Path::new(&p.image) == m)).collect();
    if !windows.is_empty() {
        windows.iter().for_each(|p| ask(p));
        gone_within(polite, || windows.iter().any(|p| macos::creation_time(p.pid) == Some(p.created)));
    }
    for (sig, wait) in [(libc::SIGTERM, TERM_WAIT), (libc::SIGKILL, TERM_WAIT)] {
        for p in inside(bundles) {
            // остановленный не примет SIGTERM, пока его не продолжат
            let _ = macos::signal(p.pid, p.created, sig);
            let _ = macos::signal(p.pid, p.created, libc::SIGCONT);
        }
        if gone_within(wait, || !inside(bundles).is_empty()) {
            return Ok(());
        }
    }
    Err("программа не закрылась".into())
}

pub fn close_app(id: &str) -> Result<(), String> {
    let app = known(id)?;
    close(&install_dirs(app), CLOSE_WAIT, macos::shield(), ask_to_quit).map_err(|e| format!("{}: {e}", app.name))
}

/// `open` передаёт переменные только заново запущенной программе; убрать унаследованную им нельзя,
/// поэтому окружение launchd должно быть верным (WP2).
fn open_args(bundle: &Path, env: &[(&str, String)]) -> Vec<std::ffi::OsString> {
    let mut args = vec![bundle.as_os_str().to_owned()];
    for (name, value) in env {
        args.push("--env".into());
        args.push(format!("{name}={value}").into());
    }
    args
}

fn proxy_env() -> Vec<(&'static str, String)> {
    ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "CLAUDE_CONFIG_DIR", "CODEX_HOME"]
        .into_iter()
        .filter_map(|name| {
            let own = crate::platform::get_user_env_opt(name).ok()?;
            Some((name, own.or_else(|| crate::platform::machine_env(name))?))
        })
        .collect()
}

fn start(app: &KnownApp) -> Result<(), String> {
    let bundle = install_dirs(app).into_iter().next().ok_or_else(|| format!("{} не установлен", app.name))?;
    let out = Command::new("/usr/bin/open")
        .args(open_args(&bundle, &proxy_env()))
        .output()
        .map_err(|e| format!("{} не запустился: {e}", app.name))?;
    out.status.success().then_some(()).ok_or_else(|| format!("{} не запустился: {}", app.name, String::from_utf8_lossy(&out.stderr).trim()))
}

pub fn restart_app(id: &str) -> Result<String, String> {
    let app = known(id)?;
    close_app(id)?;
    start(app)?;
    Ok(format!("{} перезапущен", app.name))
}

pub fn launch_app(id: &str) -> Result<String, String> {
    let app = known(id)?;
    if super::process::running_apps().contains(app.id) {
        return Ok(format!("{} уже запущен", app.name));
    }
    start(app)?;
    Ok(format!("{} запущен", app.name))
}

pub fn open_path(p: &Path) {
    if let Ok(mut child) = Command::new("/usr/bin/open").arg(p).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// Окна консоли на macOS не бывает.
pub fn hide_console(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freeze::testing_mac::Folder;

    #[test]
    fn environment_goes_through_open() {
        let args = open_args(Path::new("/x/A B.app"), &[("HTTPS_PROXY", "http://127.0.0.1:1".into())]);
        assert_eq!(args, ["/x/A B.app", "--env", "HTTPS_PROXY=http://127.0.0.1:1"].map(std::ffi::OsString::from));
    }

    fn bundle(folder: &Folder) -> PathBuf {
        let bundle = folder.path().join("Dummy.app");
        std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        std::fs::write(
            bundle.join("Contents/Info.plist"),
            "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Dummy</string></dict></plist>",
        )
        .unwrap();
        bundle
    }

    #[test]
    fn a_bundle_is_asked_first_and_then_ended_with_its_helpers() {
        let folder = Folder::new();
        let bundle = bundle(&folder);
        let mut main = folder.dummy("Dummy.app/Contents/MacOS/Dummy");
        let mut helper = folder.dummy("Dummy.app/Contents/Frameworks/helper");
        let other = folder.dummy("Other.app/Contents/MacOS/Dummy");
        let asked = std::cell::RefCell::new(vec![]);
        close(std::slice::from_ref(&bundle), Duration::from_millis(200), macos::shield(), |p| asked.borrow_mut().push(p.pid)).unwrap();
        assert_eq!(asked.into_inner(), [main.pid()], "просят только главный процесс");
        assert!(main.ends_within(Duration::from_secs(5)) && helper.ends_within(Duration::from_secs(5)));
        assert!(other.runs(), "чужой пакет не тронут");
        assert_eq!(close(&[bundle], Duration::ZERO, macos::shield(), |_| {}), Ok(()), "не запущена — нечего закрывать");
    }

    /// Пакет, в котором идёт защищённый процесс (как сеанс Claude Code, из которого всё запущено), не закрывается.
    #[test]
    fn the_bundle_we_run_from_is_not_closed() {
        let folder = Folder::new();
        let bundle = bundle(&folder);
        let main = folder.dummy("Dummy.app/Contents/MacOS/Dummy");
        let helper = folder.dummy("Dummy.app/Contents/Frameworks/helper");
        let shield = Shield::new(&[helper.pid()], macos::info);
        assert!(close(&[bundle], Duration::ZERO, &shield, |_| panic!("не просим")).is_err());
        assert!(main.runs() && helper.runs());
    }
}
