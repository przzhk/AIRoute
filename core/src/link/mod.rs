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

/// Пауза перед новой пробой прокси. Проба стоит одного соединения, а программы ждут замороженными, поэтому первые две
/// минуты она не длиннее пяти секунд.
fn probe_pause(attempt: u32) -> Duration {
    Duration::from_secs(match attempt {
        0..=3 => u64::from(attempt.max(1)),
        4..=26 => 5,
        27..=60 => 15,
        _ => 30,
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
