//! Что программа знает о связи через прокси. Эти же данные показывают окно и трей (app/src/ipc/types.ts).

use serde::Serialize;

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
