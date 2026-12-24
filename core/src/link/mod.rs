//! Что программа знает о связи через прокси. Эти же данные показывают окно и трей (app/src/ipc/types.ts).

//!
//! `machine` решает, что делать (без времени и сети), `engine` это исполняет: спрашивает прокси и службы, переключает
//! заслонку релея, замораживает программы. `country` разбирает ответы о стране.

pub mod country;
pub mod engine;
mod machine;
mod probe;
#[cfg(test)]
mod tests;

pub use machine::{Activity, Do, Input, Machine, Setup, Timing};
pub use probe::{Source, SourceKind, Targets};

use serde::Serialize;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkPhase {
    /// Выключено или прокси не добавлен.
    #[default]
    Off,
    /// Релей или sing-box запускается, страна ещё не известна.
    Starting,
    Online,
    /// Что-то изменилось (сеть, прокси, выход из сна), идёт проверка.
    Checking,
    /// Прокси не отвечает, следующая попытка назначена.
    Reconnecting,
    /// Сети нет совсем.
    Offline,
    /// Прокси вышел в стране, где сервисы ИИ закрыты.
    Blocked,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    pub phase: LinkPhase,
    /// С какого момента (мс с 1970).
    pub since: i64,
    /// Обычными словами; пусто, когда всё хорошо.
    pub reason: String,
    pub attempt: u32,
    /// Когда следующая попытка (мс с 1970).
    pub next_try_at: Option<i64>,
    /// Работает запасной прокси, программа вернётся к выбранному.
    pub on_backup: bool,
}

/// Замороженная программа.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FrozenView {
    pub id: String,
    pub name: String,
    pub processes: usize,
    pub since: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Lost,
    Back,
    Blocked,
    Frozen,
    Thawed,
    Switched,
    Returned,
    Network,
    Wake,
}

/// Строка журнала на главной.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinkEvent {
    pub ts: i64,
    pub kind: EventKind,
    pub text: String,
}

/// Заморозка программ. Для Windows её делает freeze, в тестах подделка.
pub trait Freeze: Send + Sync {
    /// Замораживает то, что запущено сейчас, и отвечает полным списком. Повторный вызов ловит запущенное позже.
    fn freeze(&self) -> Vec<FrozenView>;
    /// Сколько процессов отпущено.
    fn thaw(&self) -> usize;
    fn frozen(&self) -> Vec<FrozenView>;
}
