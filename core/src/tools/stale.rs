//! Кто открыт с тех пор, когда настроек прокси ещё не было. PAC программы перечитывают на ходу, а два вида настроек
//! достаются только новому процессу: .env Codex (codex читает его при запуске — и в приложении ChatGPT, и в
//! терминале) и переменные окружения Windows, которые нужны помощнику Antigravity. Такие программы идут напрямую,
//! пока их не перезапустят.

use super::{is_process_name, Tool};
use crate::config::{app_dir, relay_url};
use crate::{integrations, platform};
use airoute_contract::AppId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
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
    codex: Periods,
    env: Periods,
}

fn path() -> PathBuf {
    app_dir().join("applied.json")
}

fn load(path: &Path) -> Marks {
    std::fs::read(path).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

fn note_at(path: &Path, codex: bool, env: bool, now: i64) {
    let mut marks = load(path);
    let changed = [marks.codex.note(codex, now), marks.env.note(env, now)];
    if changed.contains(&true) {
        // не записалось — напоминание о перезапуске пропадёт, на сами настройки это не влияет
        let _ = serde_json::to_vec(&marks).map(|text| std::fs::write(path, text));
    }
}

/// После каждого применения настроек: стоят ли сейчас .env Codex и переменные.
pub fn note(port: u16) {
    let env = platform::get_user_env_opt("HTTPS_PROXY").is_ok_and(|v| v == Some(relay_url(port)));
    let since_1601 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos() / 100;
    note_at(&path(), integrations::codex_connected(port), env, since_1601 as i64 + 116_444_736_000_000_000);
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

/// Программы, открытые раньше, чем до них дошли настройки: им нужен перезапуск.
pub fn stale() -> Vec<AppId> {
    let codex = || platform::process_starts(|name| is_process_name(Tool::CodexCli, name));
    let antigravity = || platform::APPS.iter().filter(|a| a.app_id() == AppId::Antigravity).flat_map(platform::app_starts).collect();
    missed_apps(&load(&path()), codex, antigravity)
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

        note_at(&file, true, false, 100);
        assert_eq!(missed(&[99], &[99]), [AppId::ChatGpt], "переменных нет — Antigravity не при чём");
        assert_eq!(missed(&[101], &[]), []);

        note_at(&file, true, true, 200);
        assert_eq!(missed(&[101], &[199]), [AppId::Antigravity]);
        assert_eq!(missed(&[99, 101], &[200]), [AppId::ChatGpt]);
    }

    #[test]
    fn a_restart_of_airoute_does_not_make_connected_programs_stale() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("applied.json");
        let missed = |codex: &[i64]| missed_apps(&load(&file), || codex.to_vec(), Vec::new);
        note_at(&file, true, false, 100);
        note_at(&file, false, false, 200);
        assert_eq!(missed(&[50, 150]), [], "настройка снята: перезапускать незачем");
        note_at(&file, true, false, 300);
        assert_eq!(missed(&[150]), [], "открыт, пока настройка стояла");
        assert_eq!(missed(&[250]), [AppId::ChatGpt], "открыт, пока AIRoute был выключен");
        assert_eq!(missed(&[50]), [AppId::ChatGpt], "открыт ещё до первого включения");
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
