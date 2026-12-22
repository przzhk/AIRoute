//! Процессы: какие программы запущены, где лежит их exe, как их закрыть.

use super::super::{KnownApp, APPS};
use super::util::from_wide;
use std::collections::HashSet;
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

    /// Все процессы программы, под любым из её имён.
    pub(super) fn of(&self, app: &KnownApp) -> Vec<u32> {
        app.exes.iter().flat_map(|exe| self.named(exe)).collect()
    }

    pub(super) fn runs(&self, app: &KnownApp) -> bool {
        app.exes.iter().any(|exe| self.named(exe).next().is_some())
    }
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
