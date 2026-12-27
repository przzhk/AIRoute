//! Программы, которым нужен перезапуск: их маршрут сменили, пока они открыты. Живёт до закрытия окна.

use super::AppState;
use airoute_contract::{AppId, State};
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
        self.0.update(|all| all.retain(|marked, _| *marked != id));
    }

    /// Программу перезапустили или закрыли — пометка больше не нужна, на какой бы странице ни был человек.
    pub(super) fn watch(self, app: AppState) {
        let seen = app.pick(|s| s.map(running).unwrap_or_default());
        let listed = app.pick(|s| s.map(|s| (s.stale.clone(), s.env_vars)).unwrap_or_default());
        Effect::new(move |last: Option<(Vec<AppId>, bool)>| {
            let (running, (now, vars), last) = (seen.get(), listed.get(), last.unwrap_or_default());
            // переменные выключили — список опустел сам, без перезапуска
            let before = if last.1 == vars { last.0 } else { vec![] };
            let gone = |id: &AppId| restarted(*id, &before, &now, &running);
            if self.0.with_untracked(|all| all.keys().any(gone)) {
                self.0.update(|all| all.retain(|id, _| !gone(id)));
            }
            (now.clone(), vars)
        });
    }
}

fn running(state: &State) -> Vec<AppId> {
    state.apps.iter().filter(|a| a.running).map(|a| a.id).collect()
}

/// Программа ушла из списка открытых со старыми настройками (`before` → `now`) или закрыта.
fn restarted(id: AppId, before: &[AppId], now: &[AppId], running: &[AppId]) -> bool {
    !running.contains(&id) || before.contains(&id) && !now.contains(&id)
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

    /// Было: перезапустили сами, главная об этом уже знала, а «Программы» всё предлагали перезапуск.
    #[test]
    fn a_restart_seen_by_the_program_clears_the_mark() {
        let (gpt, both) = ([AppId::ChatGpt], [AppId::ChatGpt, AppId::Claude]);
        assert!(restarted(AppId::ChatGpt, &gpt, &[], &both));
        assert!(!restarted(AppId::ChatGpt, &gpt, &gpt, &both));
        assert!(!restarted(AppId::Claude, &[], &[], &both), "о смене маршрута знает только окно");
        assert!(restarted(AppId::ChatGpt, &gpt, &gpt, &[]), "закрыта");
    }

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
