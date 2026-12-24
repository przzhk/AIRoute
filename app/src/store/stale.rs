//! Программы, которым нужен перезапуск: их переключатель меняли, пока они открыты. Живёт до закрытия окна.

use airoute_contract::AppId;
use leptos::prelude::*;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub struct Stale(RwSignal<HashSet<AppId>>);

impl Stale {
    pub(super) fn new() -> Stale {
        Stale(RwSignal::new(HashSet::new()))
    }

    pub fn of(self, id: AppId) -> bool {
        self.0.with(|all| all.contains(&id))
    }

    /// Переключатель сменили. Вернули на место — перезапуск снова не нужен.
    pub fn flip(self, id: AppId) {
        self.0.update(|all| {
            if !all.remove(&id) {
                all.insert(id);
            }
        });
    }

    pub fn clear(self, id: AppId) {
        if self.0.with_untracked(|all| all.contains(&id)) {
            self.0.update(|all| {
                all.remove(&id);
            });
        }
    }
}
