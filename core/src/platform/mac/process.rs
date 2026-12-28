//! Список процессов (WP3). Времена запуска — FILETIME (`platform::filetime`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::discover::{install_dirs, plist_string};
use crate::freeze::macos::{self, table};
use crate::freeze::safety::Proc;
use crate::platform::{KnownApp, APPS};

/// Главный exe пакета: помощники и вложенные программы за «запущено» не считаются.
pub(super) fn main_exe(bundle: &Path) -> Option<PathBuf> {
    let name = plist_string(bundle, "CFBundleExecutable")?;
    let exe = bundle.join("Contents/MacOS").join(name);
    Some(std::fs::canonicalize(&exe).unwrap_or(exe))
}

fn mains(app: &KnownApp) -> Vec<PathBuf> {
    install_dirs(app).iter().filter_map(|b| main_exe(b)).collect()
}

/// Программа для терминала с тем же названием, что и программа с окном. Claude Code из своей установки зовётся
/// номером версии.
fn is_cli(app: &KnownApp, image: &str) -> bool {
    let name = Path::new(image).file_name().and_then(|n| n.to_str()).unwrap_or_default();
    match app.id {
        "claude" => name == "claude" || image.contains("/.local/share/claude/versions/"),
        "chatgpt" => name == "codex" || (name.starts_with("codex-") && name.ends_with("-apple-darwin")),
        _ => false,
    }
}

fn of<'a>(table: &'a [Proc], mains: &'a [PathBuf], uid: u32) -> impl Iterator<Item = &'a Proc> {
    table.iter().filter(move |p| p.uid == uid && mains.iter().any(|m| Path::new(&p.image) == m))
}

fn running(cli_too: bool) -> HashSet<&'static str> {
    let (table, me) = (table(), macos::uid());
    APPS.iter()
        .filter(|a| {
            of(&table, &mains(a), me).next().is_some() || cli_too && table.iter().any(|p| p.uid == me && is_cli(a, &p.image))
        })
        .map(|a| a.id)
        .collect()
}

pub fn running_apps() -> HashSet<&'static str> {
    running(false)
}
pub fn ai_running() -> bool {
    !running(true).is_empty()
}
pub fn app_starts(app: &KnownApp) -> Vec<i64> {
    let (table, mains) = (table(), mains(app));
    of(&table, &mains, macos::uid()).map(|p| p.created).collect()
}

/// `wanted` получает имя файла exe, а если процесс назвал себя иначе (`argv[0]`) — то и это имя:
/// у Claude Code файл называется номером версии.
pub fn process_starts(wanted: impl Fn(&str) -> bool) -> Vec<i64> {
    let me = macos::uid();
    let named = |path: &str| Path::new(path).file_name().is_some_and(|n| wanted(&n.to_string_lossy()));
    table()
        .into_iter()
        .filter(|p| p.uid == me && (named(&p.image) || macos::argv(p.pid).and_then(|a| a.into_iter().next()).is_some_and(|a| named(&a))))
        .map(|p| p.created)
        .collect()
}

pub fn wait_own_copies(wait: Duration) -> bool {
    std::env::current_exe().map_or(true, |exe| wait_copies(&exe, wait))
}

pub fn wait_copies(exe: &Path, wait: Duration) -> bool {
    let exe = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let (me, shield) = (macos::uid(), macos::shield());
    let others = || -> Vec<Proc> {
        table().into_iter().filter(|p| p.uid == me && !shield.has(p.pid) && Path::new(&p.image) == exe).collect()
    };
    let started = Instant::now();
    loop {
        let left = others();
        if left.is_empty() {
            return true;
        }
        if started.elapsed() >= wait {
            for p in left {
                let _ = macos::signal(p.pid, p.created, libc::SIGKILL);
            }
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_other_users_and_cli_namesakes_are_not_the_app() {
        let p = |pid, uid, image: &str| Proc { pid, uid, image: image.into(), ..Proc::default() };
        let main = "/Applications/Claude.app/Contents/MacOS/Claude";
        let table = [
            p(1, 501, main),
            p(2, 502, main),
            p(3, 501, "/Applications/Claude.app/Contents/Helpers/disclaimer"),
            p(4, 501, "/Users/u/.local/share/claude/versions/2.1.0"),
        ];
        let mains = [PathBuf::from(main)];
        assert_eq!(of(&table, &mains, 501).map(|p| p.pid).collect::<Vec<_>>(), [1]);
        let (claude, chatgpt) = (&APPS[0], &APPS[1]);
        assert!(is_cli(claude, &table[3].image) && !is_cli(claude, main) && !is_cli(chatgpt, &table[3].image));
        assert!(is_cli(chatgpt, "/opt/homebrew/bin/codex"));
    }

    #[test]
    fn a_process_that_is_not_there_is_not_waited_for() {
        assert!(wait_copies(Path::new("/nonexistent/airoute"), Duration::ZERO));
    }
}
