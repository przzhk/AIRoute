//! Заморозка SIGSTOP/SIGCONT и слежка за процессами (WP4). Сама работа — в `freeze::macos`: она нужна сторожу и
//! тогда, когда остальная macOS подменена (`fake-system`).

pub use crate::freeze::macos::{creation_time, hold, system_dir, Held, Method, Refusal, Scanner, Watched};

/// Очерёдности при выключении, как в Windows, у macOS нет.
pub fn ask_first_at_shutdown() {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    Asked,
    Cancelled,
    Ending,
}

pub const GUARD_NAME: &str = "AIRouteGuard";

/// Извещения о конце сеанса приходят только программе с циклом событий, а не сторожу: он отпускает всё по SIGTERM
/// и при уходе программы.
pub fn on_session(_f: impl Fn(SessionEnd) + Send + Sync + 'static) {}
