//! Заморозка программ ИИ, пока связь через прокси не годится: они стоят с нетронутой памятью и никуда не ходят.
//! Замораживает отдельный процесс-сторож (`guard`), потому что заморозка живёт, пока открыты его описатели:
//! что бы ни случилось со сторожем, Windows разморозит всё сама.

#[cfg(windows)]
mod client;
#[cfg(windows)]
mod guard;
#[cfg(windows)]
mod holder;
pub mod places;
pub mod proto;
pub mod rules;
#[cfg(all(test, windows))]
pub(crate) mod testing;

#[cfg(windows)]
// GuardFreezer — то же имя без привязки к системе
pub use client::{GuardClient, WindowsFreezer, WindowsFreezer as GuardFreezer};
#[cfg(windows)]
pub use guard::{restarts_left, run as run_guard};
pub use places::system_rules;
