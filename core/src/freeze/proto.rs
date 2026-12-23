//! Разговор программы со сторожем по трубам: строка JSON на просьбу, строка JSON в ответ. Первой идёт `hello`.

use super::rules::Rules;
use crate::link::FrozenView;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    /// `restart` — с какими аргументами запускать программу заново после сбоя.
    Hello { restart: Vec<String> },
    /// Заморозить всё под правилами и держать: новые программы сторож замораживает сам.
    Freeze { rules: Rules },
    Thaw,
    Ping,
    /// Программа закрывается штатно: всё отпустить, заново её не запускать.
    Bye,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Reply {
    /// Номер процесса самого сторожа.
    pub pid: u32,
    /// Сколько процессов отпущено этой просьбой.
    pub thawed: usize,
    /// (id, название, процессов, с какого момента)
    pub frozen: Vec<(String, String, usize, i64)>,
    /// Что не удалось заморозить, словами для журнала; каждое называется один раз.
    pub problems: Vec<String>,
}

impl Reply {
    pub fn views(&self) -> Vec<FrozenView> {
        self.frozen.iter().map(|(id, name, processes, since)| FrozenView { id: id.clone(), name: name.clone(), processes: *processes, since: *since }).collect()
    }
}
