//! Замороженное: чьи описатели держит сторож и кого замораживать при очередном проходе.

use super::rules::{views, Judge, Picked, Rules};
use crate::link::FrozenView;
use crate::platform::{hold, windows_dir, Held, Method, Refusal, Scanner};
use std::collections::{HashMap, HashSet};

/// Проходы повторяются, пока находят новое: программа успевает запустить потомка, пока замораживают соседей.
const PASSES: usize = 10;

struct Frozen {
    held: Held,
    product: usize,
    since: i64,
}

pub struct Holder {
    rules: Rules,
    judge: Judge,
    method: Method,
    scanner: Scanner,
    /// Ключ — номер и время создания: вместе они называют один процесс.
    held: HashMap<(u32, i64), Frozen>,
    /// Кого заморозить нельзя: не пробуем каждые полсекунды и не повторяем в журнале.
    refused: HashSet<(u32, i64)>,
}

impl Default for Holder {
    fn default() -> Holder {
        Holder::new(Method::detect())
    }
}

impl Holder {
    pub fn new(method: Method) -> Holder {
        let rules = Rules::default();
        let judge = Judge::new(&rules, &windows_dir());
        Holder { rules, judge, method, scanner: Scanner::default(), held: HashMap::new(), refused: HashSet::new() }
    }

    /// Есть ли что замораживать: после разморозки сторож больше не смотрит на процессы.
    pub fn active(&self) -> bool {
        !self.rules.is_empty()
    }

    /// Новые правила и проход по ним. Отвечает тем, что не удалось.
    pub fn freeze(&mut self, rules: Rules) -> Vec<String> {
        if rules != self.rules {
            self.judge = Judge::new(&rules, &windows_dir());
            self.rules = rules;
            self.refused.clear();
        }
        self.pass()
    }

    /// Замораживает то, что появилось под правилами, и отпускает то, что под них больше не подходит или завершается.
    pub fn pass(&mut self) -> Vec<String> {
        let mut problems = vec![];
        if !self.active() {
            self.release(|_, _| false);
            return problems;
        }
        for _ in 0..PASSES {
            let seen = self.scanner.scan();
            // Windows не отдала список: прежнее остаётся замороженным
            if seen.is_empty() {
                break;
            }
            let mut picked = self.judge.select(&seen);
            // сначала родители: замороженный уже никого не запустит
            picked.sort_by_key(|p| p.created);
            let wanted: HashMap<(u32, i64), usize> = picked.iter().map(|p| ((p.pid, p.created), p.product)).collect();
            self.release(|key, frozen| match wanted.get(key) {
                // завершаемый под отладкой не исчезнет, пока его держат
                Some(&product) if !frozen.held.gone() => {
                    frozen.product = product;
                    true
                }
                _ => false,
            });
            let alive: HashSet<(u32, i64)> = seen.iter().map(|p| (p.pid, p.created)).collect();
            self.refused.retain(|key| alive.contains(key));
            if !self.hold_new(&picked, &mut problems) {
                break;
            }
        }
        problems
    }

    fn hold_new(&mut self, picked: &[Picked], problems: &mut Vec<String>) -> bool {
        let mut new = false;
        for p in picked {
            let key = (p.pid, p.created);
            if self.held.contains_key(&key) || self.refused.contains(&key) {
                continue;
            }
            match hold(p.pid, p.created, self.method, |image, command| self.judge.confirms(p.product, image, command)) {
                Ok(held) => {
                    self.held.insert(key, Frozen { held, product: p.product, since: chrono::Utc::now().timestamp_millis() });
                    new = true;
                }
                Err(Refusal::Gone) => {}
                Err(why) => {
                    self.refused.insert(key);
                    let name = self.rules.products.get(p.product).map(|p| p.name.as_str()).unwrap_or_default();
                    match why {
                        Refusal::Debugged => problems.push(format!("{name}: процесс {} под отладчиком, не заморожен", p.pid)),
                        Refusal::Failed(e) => problems.push(format!("{name}: процесс {} не заморожен: {e}", p.pid)),
                        _ => {}
                    }
                }
            }
        }
        new
    }

    /// Отпускает то, что не проходит `keep`.
    fn release(&mut self, mut keep: impl FnMut(&(u32, i64), &mut Frozen) -> bool) -> usize {
        let dropped: Vec<(u32, i64)> = self.held.iter_mut().filter_map(|(key, frozen)| (!keep(key, frozen)).then_some(*key)).collect();
        for key in &dropped {
            if let Some(frozen) = self.held.remove(key) {
                frozen.held.thaw();
            }
        }
        dropped.len()
    }

    /// Всё отпустить и перестать смотреть на процессы. Отвечает, сколько процессов отпущено.
    pub fn thaw(&mut self) -> usize {
        self.rules = Rules::default();
        self.judge = Judge::new(&self.rules, &windows_dir());
        self.refused.clear();
        self.release(|_, _| false)
    }

    pub fn frozen(&self) -> Vec<FrozenView> {
        views(&self.rules, self.held.values().map(|f| (f.product, f.since)))
    }
}
