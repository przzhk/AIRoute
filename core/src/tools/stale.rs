//! Кто открыт с тех пор, когда настроек прокси ещё не было. PAC программы перечитывают на ходу, а два вида настроек
//! достаются только новому процессу: .env Codex (codex читает его при запуске — и в приложении ChatGPT, и в
//! терминале) и переменные окружения Windows, которые нужны помощнику Antigravity. Такие программы идут напрямую,
//! пока их не перезапустят.

use super::{is_process_name, Tool};
use crate::config::{app_dir, relay_url, Config};
use crate::{integrations, platform};
use airoute_contract::AppId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// Прошлые отрезки нужны, чтобы перезапуск AIRoute или релея не объявлял устаревшими тех, кто открыт при настройке.
const KEPT: usize = 8;

/// Отрезки времени (FILETIME), когда настройка стояла; у нынешнего конец 0.
#[derive(Default, Serialize, Deserialize)]
struct Periods(Vec<(i64, i64)>);

impl Periods {
    fn open(&self) -> bool {
        self.0.last().is_some_and(|&(_, until)| until == 0)
    }

    /// true — настройка появилась или пропала.
    fn note(&mut self, present: bool, now: i64) -> bool {
        if present == self.open() {
            return false;
        }
        if present {
            self.0.push((now, 0));
            self.0.drain(..self.0.len().saturating_sub(KEPT));
        } else if let Some(last) = self.0.last_mut() {
            last.1 = now;
        }
        true
    }

    /// Настройка стоит, а программа, запущенная в `created`, её не получила.
    fn missed(&self, created: i64) -> bool {
        self.open()
            && self.0.last().is_some_and(|&(from, _)| created < from)
            && !self.0.iter().any(|&(from, until)| from <= created && created < until)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Marks {
    /// Порт релея, на который указывали настройки; 0 — ещё не известен.
    #[serde(default)]
    port: u16,
    codex: Periods,
    env: Periods,
}

fn path() -> PathBuf {
    app_dir().join("applied.json")
}

fn load(path: &Path) -> Marks {
    std::fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn save(path: &Path, marks: &Marks) {
    // не записалось — напоминание о перезапуске собьётся, на сами настройки это не влияет
    let _ = serde_json::to_vec(marks).map(|text| std::fs::write(path, text));
}

/// При запуске программы, до первого применения. Отметок ещё нет (обновились с 2.7.0), а выключатель уже включён:
/// сейчас его никто не трогал, настройки ставила прежняя версия, и открытые при ней программы их получили.
pub fn start(c: &Config) {
    start_at(&path(), c);
}

fn start_at(path: &Path, c: &Config) {
    if path.exists() {
        return;
    }
    let always = |on: bool| Periods(if on { vec![(0, 0)] } else { vec![] });
    save(path, &Marks { codex: always(c.codex_cli()), env: always(c.system_pac && c.env_vars), port: c.relay_port });
}

fn note_at(path: &Path, codex: bool, env: bool, port: u16, now: i64) {
    let mut marks = load(path);
    let moved = marks.port != port;
    if moved && marks.port != 0 {
        // открытые раньше обращаются к прежнему порту: для них настройки ещё не было
        marks = Marks::default();
    }
    marks.port = port;
    let changed = [marks.codex.note(codex, now), marks.env.note(env, now), moved];
    if changed.contains(&true) {
        save(path, &marks);
    }
}

/// После каждого применения настроек: стоят ли сейчас .env Codex и переменные.
pub fn note(port: u16) {
    let env = platform::get_user_env_opt("HTTPS_PROXY").is_ok_and(|v| v == Some(relay_url(port)));
    let since_1601 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() / 100;
    note_at(&path(), integrations::codex_connected(port), env, port, since_1601 as i64 + 116_444_736_000_000_000);
}

/// Процессы не читаются, пока настройка не стоит.
fn missed_apps(marks: &Marks, codex: impl FnOnce() -> Vec<i64>, antigravity: impl FnOnce() -> Vec<i64>) -> Vec<AppId> {
    let mut out = vec![];
    if marks.codex.open() && codex().into_iter().any(|created| marks.codex.missed(created)) {
        out.push(AppId::ChatGpt);
    }
    if marks.env.open() && antigravity().into_iter().any(|created| marks.env.missed(created)) {
        out.push(AppId::Antigravity);
    }
    out
}

/// Что ответил прошлый расчёт: пока там пусто, пересчитывать по таймеру нечего.
static SHOWN: Mutex<Vec<AppId>> = Mutex::new(Vec::new());

fn shown() -> std::sync::MutexGuard<'static, Vec<AppId>> {
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn find() -> Vec<AppId> {
    let codex = || platform::process_starts(|name| is_process_name(Tool::CodexCli, name));
    let antigravity = || platform::APPS.iter().filter(|a| a.app_id() == AppId::Antigravity).flat_map(platform::app_starts).collect();
    missed_apps(&load(&path()), codex, antigravity)
}

/// Программы, открытые раньше, чем до них дошли настройки: им нужен перезапуск.
pub fn stale() -> Vec<AppId> {
    let now = find();
    shown().clone_from(&now);
    now
}

/// true — кого-то из ждавших перезапуска уже перезапустили или закрыли: состояние пора отдать заново.
pub fn restarted() -> bool {
    let before = shown().clone();
    differs(&before, find)
}

fn differs(before: &[AppId], now: impl FnOnce() -> Vec<AppId>) -> bool {
    !before.is_empty() && now() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: ChatGPT, открытый до включения AIRoute, шёл напрямую, и ничего об этом не говорило.
    #[test]
    fn only_a_program_started_before_the_settings_needs_a_restart() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("applied.json");
        let missed = |codex: &[i64], antigravity: &[i64]| missed_apps(&load(&file), || codex.to_vec(), || antigravity.to_vec());
        assert_eq!(missed(&[1], &[1]), []);

        note_at(&file, true, false, 1, 100);
        assert_eq!(missed(&[99], &[99]), [AppId::ChatGpt], "переменных нет — Antigravity не при чём");
        assert_eq!(missed(&[101], &[]), []);

        note_at(&file, true, true, 1, 200);
        assert_eq!(missed(&[101], &[199]), [AppId::Antigravity]);
        assert_eq!(missed(&[99, 101], &[200]), [AppId::ChatGpt]);
    }

    #[test]
    fn a_restart_of_airoute_does_not_make_connected_programs_stale() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("applied.json");
        let missed = |codex: &[i64]| missed_apps(&load(&file), || codex.to_vec(), Vec::new);
        note_at(&file, true, false, 1, 100);
        note_at(&file, false, false, 1, 200);
        assert_eq!(missed(&[50, 150]), [], "настройка снята: перезапускать незачем");
        note_at(&file, true, false, 1, 300);
        assert_eq!(missed(&[150]), [], "открыт, пока настройка стояла");
        assert_eq!(missed(&[250]), [AppId::ChatGpt], "открыт, пока AIRoute был выключен");
        assert_eq!(missed(&[50]), [AppId::ChatGpt], "открыт ещё до первого включения");
    }

    /// Было: после обновления с 2.7.0 всё открытое объявлялось идущим напрямую.
    #[test]
    fn settings_left_by_the_previous_version_count_as_always_there() {
        let d = tempfile::tempdir().unwrap();
        let on = Config { system_pac: true, env_vars: true, relay_port: 1, groups: [("openai".to_string(), true)].into(), ..Config::default() };
        let missed = |file: &Path| missed_apps(&load(file), || vec![50], || vec![50]);
        let updated = d.path().join("updated.json");
        start_at(&updated, &on);
        note_at(&updated, true, true, 1, 100);
        assert_eq!(missed(&updated), [], "выключатель был включён ещё при прежней версии");

        // выключатель включают сейчас
        let fresh = d.path().join("fresh.json");
        start_at(&fresh, &Config { system_pac: false, ..on.clone() });
        note_at(&fresh, true, true, 1, 100);
        assert_eq!(missed(&fresh), [AppId::ChatGpt, AppId::Antigravity]);
        // следующий запуск отметки не переписывает
        start_at(&fresh, &on);
        assert_eq!(missed(&fresh), [AppId::ChatGpt, AppId::Antigravity]);
    }

    #[test]
    fn the_state_is_recomputed_only_while_someone_waits_for_a_restart() {
        assert!(!differs(&[], || unreachable!("пустой список не пересчитывают")));
        assert!(!differs(&[AppId::ChatGpt], || vec![AppId::ChatGpt]));
        assert!(differs(&[AppId::ChatGpt], Vec::new), "перезапустили");
    }

    #[test]
    fn only_recent_periods_are_kept() {
        let mut periods = Periods::default();
        for now in 1..=40 {
            periods.note(now % 2 == 1, now);
        }
        assert_eq!(periods.0.len(), KEPT);
    }
}
