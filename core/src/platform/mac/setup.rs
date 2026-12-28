//! Нужное установщикам (WP3).

use std::path::Path;
use std::process::Command;

use crate::freeze::macos;
use crate::freeze::safety::Proc;

fn codesign(args: &[&str], path: &Path) -> Result<std::process::Output, String> {
    Command::new("/usr/bin/codesign").args(args).arg(path).output().map_err(|e| format!("подпись не проверить: {e}"))
}

/// Идентификатор команды разработчика из проверенной подписи (`Apple` — для частей самой системы).
/// Сравнивать с ним, а не с названиями: название в сертификате выбирает владелец. Сеть не нужна.
/// Самоподписанное и подписанное «на месте» не проходит.
pub fn file_signer(path: &Path) -> Result<String, String> {
    let checked = codesign(&["--verify", "--deep", "--strict", "-R=anchor apple generic"], path)?;
    if !checked.status.success() {
        return Err(format!("подпись не прошла проверку: {}", String::from_utf8_lossy(&checked.stderr).trim()));
    }
    let shown = codesign(&["--display", "--verbose=2"], path)?;
    match team(&String::from_utf8_lossy(&shown.stderr)) {
        Some(team) => Ok(team),
        None if codesign(&["--verify", "-R=anchor apple"], path)?.status.success() => Ok("Apple".into()),
        None => Err("в подписи нет команды разработчика".into()),
    }
}

fn team(shown: &str) -> Option<String> {
    let team = shown.lines().find_map(|l| l.strip_prefix("TeamIdentifier="))?.trim();
    (!team.is_empty() && team != "not set").then(|| team.to_string())
}

/// `pid` и его потомки, сначала самые дальние. Только если это наш потомок: чужие деревья не трогаются.
fn tree(table: &[Proc], pid: u32, me: u32) -> Vec<(u32, i64)> {
    let parent = |pid: u32| table.iter().find(|p| p.pid == pid).map(|p| p.parent);
    let ours = std::iter::successors(parent(pid), |&p| parent(p)).take(64).any(|p| p == me);
    let Some(root) = table.iter().find(|p| p.pid == pid).filter(|_| ours && pid != me) else { return vec![] };
    let mut found = vec![(root.pid, root.created)];
    let mut at = 0;
    while let Some(&(of, _)) = found.get(at) {
        for p in table.iter().filter(|p| p.parent == of && p.pid > 1) {
            if !found.iter().any(|f| f.0 == p.pid) {
                found.push((p.pid, p.created));
            }
        }
        at += 1;
    }
    found.reverse();
    found
}

pub fn kill_tree(pid: u32) {
    for (pid, created) in tree(&macos::table(), pid, std::process::id()) {
        let _ = macos::signal(pid, created, libc::SIGKILL);
    }
}

/// Установка в /Applications не требует повышения прав у администратора.
pub fn elevates_as_self() -> bool {
    false
}

pub fn run_elevated(_program: &Path, _args: &[String], _dir: &Path) -> std::io::Result<u32> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_signed_and_a_script_is_not() {
        assert_eq!(file_signer(Path::new("/bin/ls")), Ok("Apple".into()));
        let d = tempfile::tempdir().unwrap();
        let script = d.path().join("install.sh");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        assert!(file_signer(&script).is_err());
        assert!(file_signer(&d.path().join("missing")).is_err());
    }

    #[test]
    fn team_is_read_from_the_description() {
        assert_eq!(team("Identifier=x\nTeamIdentifier=Q6L2SF6YDW\n"), Some("Q6L2SF6YDW".into()));
        assert_eq!(team("TeamIdentifier=not set\n"), None);
    }

    #[test]
    fn only_our_own_tree_is_killed() {
        let p = |pid, parent| Proc { pid, parent, created: i64::from(pid), ..Proc::default() };
        let table = [p(10, 1), p(20, 10), p(30, 20), p(31, 30), p(32, 30), p(40, 1)];
        let pids = |v: Vec<(u32, i64)>| v.into_iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(pids(tree(&table, 30, 10)), [32, 31, 30]);
        assert_eq!(pids(tree(&table, 40, 10)), [] as [u32; 0], "чужой");
        assert_eq!(pids(tree(&table, 10, 10)), [] as [u32; 0], "сами");
        assert_eq!(pids(tree(&table, 10, 30)), [] as [u32; 0], "предок");
    }
}
