//! Программы, которым нужен перезапуск: их маршрут сменили, пока они открыты. Живёт до закрытия окна.

use airoute_contract::AppId;
use leptos::prelude::*;
use std::collections::HashMap;

/// Маршрут, под которым программа открыта. Записи есть только у тех, у кого он разошёлся с нынешним.
type Under = HashMap<AppId, bool>;

#[derive(Clone, Copy)]
pub struct Stale(RwSignal<Under>);

impl Stale {
    pub(super) fn new() -> Stale {
        Stale(RwSignal::new(HashMap::new()))
    }

    pub fn of(self, id: AppId) -> bool {
        self.0.with(|all| all.contains_key(&id))
    }

    /// Команда сменить маршрут прошла: было `before`, стало `now`.
    pub fn switched(self, id: AppId, before: bool, now: bool) {
        self.0.update(|all| note(all, id, before, now));
    }

    pub fn clear(self, id: AppId) {
        if self.0.with_untracked(|all| all.contains_key(&id)) {
            self.0.update(|all| {
                all.remove(&id);
            });
        }
    }
}

/// Вернули на прежнее место — перезапуск снова не нужен; повтор того же значения ничего не меняет.
fn note(all: &mut Under, id: AppId, before: bool, now: bool) {
    let under = *all.get(&id).unwrap_or(&before);
    if under == now {
        all.remove(&id);
    } else {
        all.insert(id, under);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_follows_what_was_applied_not_how_often_it_was_pressed() {
        let (mut all, id) = (Under::new(), AppId::Claude);
        // двойное нажатие: обе команды несут одно значение
        note(&mut all, id, true, false);
        note(&mut all, id, true, false);
        assert!(all.contains_key(&id));
        // второй ответ пришёл, когда состояние уже новое
        note(&mut all, id, false, false);
        assert!(all.contains_key(&id));
        note(&mut all, id, false, true);
        assert!(all.is_empty());
        note(&mut all, id, true, true);
        assert!(all.is_empty());
    }
}
