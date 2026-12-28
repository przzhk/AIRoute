//! Помощник не должен переживать AIRoute (WP3). Заданий Windows здесь нет: за помощником стоит оболочка,
//! держащая конец трубы. Не станет AIRoute, как бы это ни случилось, — труба закроется, и оболочка его завершит.

use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

use crate::freeze::macos::Watched;

/// Оболочка, завершающая `pid`, когда закроется труба.
fn watcher(pid: u32) -> std::io::Result<(Child, Option<ChildStdin>)> {
    let mut shell = Command::new("/bin/sh")
        .args(["-c", "trap '' HUP INT TERM; read -r _; kill -9 \"$1\"", "sh", &pid.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // своей группой: Ctrl+C в терминале не должен снять её раньше помощника
        .process_group(0)
        .spawn()?;
    let pipe = shell.stdin.take();
    Ok((shell, pipe))
}

/// Пока помощник идёт, за ним следят; кончился сам — оболочка снимается первой, чтобы его номер, доставшись
/// другому процессу, не был завершён по ошибке.
fn guard_child(pid: u32, mut shell: Child, pipe: Option<ChildStdin>) -> Result<(), String> {
    let Some(helper) = Watched::open(pid) else {
        let _ = shell.kill();
        let _ = shell.wait();
        return Ok(());
    };
    std::thread::spawn(move || {
        while !helper.ends_within(Duration::from_secs(3600)) {}
        let _ = shell.kill();
        let _ = shell.wait();
        drop(pipe);
    });
    Ok(())
}

pub fn end_with_us(child: &Child) -> Result<(), String> {
    let (shell, pipe) = watcher(child.id()).map_err(|e| format!("не удалось присмотреть за помощником: {e}"))?;
    guard_child(child.id(), shell, pipe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn the_helper_is_ended_when_the_pipe_closes() {
        let mut helper = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let (mut shell, pipe) = watcher(helper.id()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(helper.try_wait().unwrap().is_none(), "пока труба открыта, помощник идёт");
        drop(pipe);
        assert_eq!(helper.wait().unwrap().signal(), Some(libc::SIGKILL));
        shell.wait().unwrap();
    }

    #[test]
    fn a_helper_that_ends_by_itself_is_left_alone() {
        let mut helper = Command::new("/bin/sleep").arg("0.2").spawn().unwrap();
        end_with_us(&helper).unwrap();
        assert!(helper.wait().unwrap().success());
    }
}
