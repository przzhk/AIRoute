//! Процессы: какие программы запущены, где лежит их exe, как их закрыть.

use super::super::{KnownApp, APPS};
use super::util::from_wide;
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{Owned, PWSTR};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

/// Один снимок всех процессов: номер и имя файла.
pub(super) struct Snapshot(Vec<(u32, String)>);

impl Snapshot {
    pub(super) fn take() -> Snapshot {
        let mut out = vec![];
        // SAFETY: снимок закрывает Owned, размер записи указан до первого чтения
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Snapshot(out) };
            let snapshot = Owned::new(snapshot);
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut next = Process32FirstW(*snapshot, &mut e);
            while next.is_ok() {
                out.push((e.th32ProcessID, from_wide(&e.szExeFile)));
                next = Process32NextW(*snapshot, &mut e);
            }
        }
        Snapshot(out)
    }

    fn named<'a>(&'a self, exe: &'a str) -> impl Iterator<Item = u32> + 'a {
        self.0.iter().filter(move |(_, name)| name.eq_ignore_ascii_case(exe)).map(|&(pid, _)| pid)
    }

    /// Номера процессов, чьё имя файла подходит под `wanted`.
    pub(super) fn pids(&self, wanted: impl Fn(&str) -> bool) -> Vec<u32> {
        self.0.iter().filter(|(_, name)| wanted(name)).map(|&(pid, _)| pid).collect()
    }

    fn processes<'a>(&'a self, app: &'a KnownApp) -> impl Iterator<Item = u32> + 'a {
        app.exes.iter().flat_map(|exe| self.named(exe)).filter(|&pid| !app.cli_namesake || is_desktop(&image_path(pid)))
    }

    /// Все процессы программы, под любым из её имён.
    pub(super) fn of(&self, app: &KnownApp) -> Vec<u32> {
        self.processes(app).collect()
    }

    pub(super) fn runs(&self, app: &KnownApp) -> bool {
        self.processes(app).next().is_some()
    }
}

/// Программа с окном собрана на Electron: рядом с exe лежит resources\app.asar. У Claude Code и Codex CLI его нет,
/// где бы они ни стояли. Если путь узнать нельзя, процесс не считаем программой и не закрываем.
fn is_desktop(exe: &str) -> bool {
    Path::new(exe).parent().is_some_and(|dir| dir.join(r"resources\app.asar").is_file())
}

/// Полный путь к exe процесса; пусто, если Windows не разрешает его узнать.
pub(super) fn image_path(pid: u32) -> String {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: описатель закрывает Owned, размер буфера передан вместе с ним
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let process = Owned::new(process);
        if QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_err() {
            return String::new();
        }
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Завершает процессы и ждёт каждый до трёх секунд. Закрылись ли все, проверяет вызывающий новым снимком.
pub(super) fn kill(pids: &[u32]) {
    for &pid in pids {
        // SAFETY: описатель закрывает Owned
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let process = Owned::new(process);
                let _ = TerminateProcess(*process, 0);
                WaitForSingleObject(*process, 3000);
            }
        }
    }
}

/// Какие из известных программ сейчас запущены.
pub fn running_apps() -> HashSet<&'static str> {
    let snapshot = Snapshot::take();
    APPS.iter().filter(|a| snapshot.runs(a)).map(|a| a.id).collect()
}

/// Ждёт, пока закроются другие копии этого же exe, а не успевшие за wait завершает.
/// true — все закрылись сами.
pub fn wait_own_copies(wait: Duration) -> bool {
    let Ok(me) = std::env::current_exe() else { return true };
    let name = me.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mine = me.to_string_lossy().into_owned();
    let others = || -> Vec<u32> {
        let snapshot = Snapshot::take();
        snapshot.named(&name).filter(|&pid| pid != std::process::id() && image_path(pid).eq_ignore_ascii_case(&mine)).collect()
    };
    let started = Instant::now();
    loop {
        let left = others();
        if left.is_empty() {
            return true;
        }
        if started.elapsed() >= wait {
            kill(&left);
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    /// Имя, которого нет ни у одной настоящей программы: тест не должен увидеть работающие Claude и Claude Code.
    const EXE: &str = "airoute-test-claude.exe";

    /// Копия ping.exe под именем программы: просто живёт, пока её не закроют.
    fn run_copy(dir: &Path, name: &str) -> Child {
        std::fs::create_dir_all(dir).unwrap();
        let exe = dir.join(name);
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
        Command::new(exe).args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap()
    }

    /// Было: «Перезапустить» у Claude закрывало и Claude Code, у них один и тот же claude.exe.
    #[test]
    fn command_line_namesake_is_not_the_desktop_program() {
        let d = tempfile::tempdir().unwrap();
        let app = KnownApp { exes: &[EXE], ..APPS[0] };
        let mut cli = run_copy(&d.path().join("cli"), EXE);
        let only_cli = (Snapshot::take().of(&app), Snapshot::take().runs(&app));
        std::fs::create_dir_all(d.path().join("app/resources")).unwrap();
        std::fs::write(d.path().join("app/resources/app.asar"), b"").unwrap();
        let mut desktop = run_copy(&d.path().join("app"), EXE);
        let both = Snapshot::take().of(&app);
        kill(&both);
        let cli_alive = cli.try_wait().unwrap().is_none();
        for child in [&mut cli, &mut desktop] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!(only_cli, (vec![], false), "открыт только Claude Code: программа не запущена");
        assert_eq!(both, [desktop.id()]);
        assert!(cli_alive, "Claude Code закрыт вместе с программой");
    }

    /// Было: «Перезапустить» у ChatGPT закрывало и Codex CLI, он называется так же, как старая программа Codex.
    #[test]
    fn codex_cli_is_not_chatgpt() {
        const CHATGPT: &str = "airoute-test-chatgpt.exe";
        const CODEX: &str = "airoute-test-codex.exe";
        let d = tempfile::tempdir().unwrap();
        let app = KnownApp { exes: &[CHATGPT, CODEX], ..*APPS.iter().find(|a| a.id == "chatgpt").unwrap() };
        let mut cli = run_copy(&d.path().join("cli"), CODEX);
        let only_cli = Snapshot::take().runs(&app);
        std::fs::create_dir_all(d.path().join("app/resources")).unwrap();
        std::fs::write(d.path().join("app/resources/app.asar"), b"").unwrap();
        let mut chatgpt = run_copy(&d.path().join("app"), CHATGPT);
        let mut old_codex = run_copy(&d.path().join("app"), CODEX);
        let found = Snapshot::take().of(&app);
        kill(&found);
        let cli_alive = cli.try_wait().unwrap().is_none();
        for child in [&mut cli, &mut chatgpt, &mut old_codex] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(!only_cli, "открыт только Codex CLI: ChatGPT не запущен");
        assert_eq!(found, [chatgpt.id(), old_codex.id()], "ChatGPT и старая программа Codex находятся");
        assert!(cli_alive, "Codex CLI закрыт вместе с ChatGPT");
    }
}
