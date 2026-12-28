//! Заморозка программ ИИ, пока связь через прокси не годится: они стоят с нетронутой памятью и никуда не ходят.
//! Замораживает отдельный процесс-сторож (`guard`). В Windows заморозка живёт, пока открыты его описатели:
//! что бы ни случилось со сторожем, система разморозит всё сама. В macOS (SIGSTOP) сама не разморозит, поэтому там
//! замороженное записано в файл, и его разбирают «мертвая рука», программа и следующий сторож (`macos`).

#[cfg(any(windows, target_os = "macos"))]
mod client;
#[cfg(any(windows, target_os = "macos"))]
mod guard;
#[cfg(any(windows, target_os = "macos"))]
mod holder;
/// Процессы macOS. Нужны сторожу и при `fake-system`: проверки замораживают настоящие подставные программы.
#[cfg(target_os = "macos")]
pub mod macos;
pub mod places;
#[cfg(target_os = "macos")]
mod places_mac;
pub mod proto;
pub mod rules;
pub mod safety;
#[cfg(all(test, windows))]
pub(crate) mod testing;
#[cfg(all(test, target_os = "macos"))]
pub(crate) mod testing_mac;

#[cfg(any(windows, target_os = "macos"))]
pub use client::{GuardClient, GuardFreezer};
// прежнее имя: так её зовут проверки Windows
#[cfg(windows)]
pub use client::GuardFreezer as WindowsFreezer;
#[cfg(any(windows, target_os = "macos"))]
pub use guard::{restarts_left, run as run_guard};
/// Оставить отметку о сбое: по ней сторож macOS решает, запускать ли программу снова (кода выхода он не видит).
#[cfg(target_os = "macos")]
pub use guard::crash_marker;
/// Сторож службы приложения macOS: свои действия, когда службы не стало.
#[cfg(target_os = "macos")]
pub use guard::{run_with as run_guard_with, GuardHost};
pub use places::system_rules;
