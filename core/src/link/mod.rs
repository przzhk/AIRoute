//! Что программа знает о связи через прокси. Эти же данные показывают окно и трей.

//!
//! `machine` решает, что делать (без времени и сети), `engine` это исполняет: спрашивает прокси и службы, переключает
//! заслонку релея, замораживает программы. `country` разбирает ответы о стране.

pub mod country;
pub mod engine;
mod machine;
mod probe;
#[cfg(test)]
mod tests;

pub use airoute_contract::{EventKind, FrozenView, LinkEvent, LinkPhase, LinkView};
pub use machine::{Activity, Do, Input, Machine, Setup, Timing};
pub use probe::{Source, SourceKind, Targets};

use std::time::Duration;

/// Пауза перед новой пробой молчащего прокси — по тому, сколько длится обрыв. Проба стоит одного соединения, а
/// программы ждут замороженными: первую минуту спрашиваем каждую секунду, дальше всё реже.
fn probe_pause(broken_for: Duration) -> Duration {
    Duration::from_secs(match broken_for.as_secs() {
        0..=59 => 1,
        60..=599 => 2,
        600..=3599 => 5,
        _ => 15,
    })
}

/// Паузы между попытками поднять релей или sing-box: после восьмой секунды всё реже, дальше каждые полминуты без конца.
const RETRY_SECONDS: [u64; 6] = [1, 2, 4, 8, 15, 30];

/// Пауза перед попыткой с этим номером (с первой).
pub fn backoff(attempt: u32) -> Duration {
    let i = (attempt.max(1) - 1).min(RETRY_SECONDS.len() as u32 - 1);
    Duration::from_secs(RETRY_SECONDS[i as usize])
}

/// Заморозка программ. Для Windows её делает freeze, в тестах подделка.
pub trait Freeze: Send + Sync {
    /// Замораживает то, что запущено сейчас, и отвечает полным списком. Повторный вызов ловит запущенное позже.
    fn freeze(&self) -> Vec<FrozenView>;
    /// Сколько процессов отпущено.
    fn thaw(&self) -> usize;
}
