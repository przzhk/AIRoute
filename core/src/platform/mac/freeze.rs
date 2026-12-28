//! Заморозка SIGSTOP/SIGCONT и слежка за процессами (WP4).\n//! Отладочные сборки и проверки могут слать сигналы только программам из `$TMPDIR/**/airoute-test*`.

use std::time::Duration;

use crate::freeze::rules::Seen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Signal,
}
impl Method {
    pub fn detect() -> Method {
        Method::Signal
    }
}

/// Замороженный процесс. В отличие от Windows сам не оттаивает, если держатель умер.
pub struct Held {
    pid: u32,
    created: i64,
}
impl Held {
    pub fn thaw(self) {
        todo!("WP4")
    }
    pub fn gone(&self) -> bool {
        todo!("WP4")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Gone,
    NotOurs,
    Debugged,
    Failed(String),
}

pub fn hold(pid: u32, created: i64, method: Method, check: impl FnOnce(&str, Option<&str>) -> bool) -> Result<Held, Refusal> {
    todo!("WP4")
}

#[derive(Default)]
pub struct Scanner {}
impl Scanner {
    pub fn scan(&mut self) -> Vec<Seen> {
        todo!("WP4")
    }
}

/// Папка системы, программы из которой не замораживаются.
pub fn system_dir() -> String {
    todo!("WP4")
}

/// Чужой процесс под наблюдением (kqueue NOTE_EXIT).
pub struct Watched {
    pid: u32,
}
impl Watched {
    pub fn open(pid: u32) -> Option<Watched> {
        todo!("WP4")
    }
    pub fn ends_within(&self, wait: Duration) -> bool {
        todo!("WP4")
    }
    /// Код чужого (не дочернего) процесса macOS не отдаёт.
    pub fn exit_code(&self) -> Option<u32> {
        None
    }
    pub fn kill(&self) {
        todo!("WP4")
    }
    pub fn image(&self) -> String {
        todo!("WP4")
    }
}

/// FILETIME запуска процесса по номеру.
pub fn creation_time(pid: u32) -> Option<i64> {
    todo!("WP4")
}

pub fn ask_first_at_shutdown() {
    todo!("WP4")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    Asked,
    Cancelled,
    Ending,
}

pub const GUARD_NAME: &str = "AIRouteGuard";

pub fn on_session(f: impl Fn(SessionEnd) + Send + Sync + 'static) {
    todo!("WP4")
}
