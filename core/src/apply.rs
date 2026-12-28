//! Приводит систему в соответствие с настройками.
//!
//! Включает интеграции, только когда включён главный выключатель и локальный релей готов принимать соединения.
//! Если релей не готов, все интеграции снимаются: система не должна указывать на неработающий порт. Исключение —
//! включённая защита: пока релей перезапускается, вызывающий передаёт ready = true, и подключение остаётся.
//! Что ставить и что возвращать, решает учёт в owned.rs, поэтому чужие настройки не трогаются.

use crate::config::Config;
use crate::route::{build_pac, Rules};
use crate::{integrations as i, platform};
use std::time::Duration;

/// Какие интеграции должны быть включены с учётом готовности релея.
pub fn effective(c: &Config, relay_ready: bool) -> Config {
    let mut e = c.clone();
    if !c.system_pac || !relay_ready || c.proxies.is_empty() {
        e.disable_integrations();
    }
    e
}

/// Шаги применения. Отдельно от apply_with: порядок и тексты ошибок проверяются без настоящей системы.
trait System {
    fn pac(&mut self, e: &Config) -> Result<(), String>;
    fn claude(&mut self, e: &Config) -> Result<(), String>;
    /// Убирает обёртку codex.cmd и её запись в PATH: их ставили версии до 2.5.
    fn old_codex_wrapper(&mut self) -> Result<(), String>;
    fn codex(&mut self, e: &Config) -> Result<(), String>;
    fn antigravity_installed(&mut self) -> bool;
    fn antigravity(&mut self, e: &Config) -> Result<(), String>;
    fn env_vars(&mut self, e: &Config) -> Result<(), String>;
}

struct Windows;

/// Как назвать шаг системного прокси в сообщении о неудаче.
const PAC_STEP: &str = if cfg!(target_os = "macos") { "Автонастройка прокси" } else { "Автонастройка Windows" };

impl System for Windows {
    fn pac(&mut self, e: &Config) -> Result<(), String> {
        // тело PAC — то же, что отдаёт релей: по нему видно, изменилось ли что-то для программ
        platform::set_system_pac(e.system_pac, e.relay_port, &build_pac(&Rules::new(e), e.relay_port))
    }
    fn claude(&mut self, e: &Config) -> Result<(), String> {
        i::set_claude_code(e.claude_code(), e.relay_port)
    }
    fn old_codex_wrapper(&mut self) -> Result<(), String> {
        i::remove_codex_wrapper()
    }
    fn codex(&mut self, e: &Config) -> Result<(), String> {
        if i::set_codex_env(e.codex_cli(), e.relay_port)? {
            i::stop_codex_daemon();
        }
        Ok(())
    }
    fn antigravity_installed(&mut self) -> bool {
        i::antigravity_installed()
    }
    fn antigravity(&mut self, e: &Config) -> Result<(), String> {
        i::set_antigravity(e.antigravity, e.relay_port)
    }
    fn env_vars(&mut self, e: &Config) -> Result<(), String> {
        i::set_env_vars(e.env_vars, e.relay_port)
    }
}

pub fn apply_all(c: &Config, relay_ready: bool) -> Vec<String> {
    // одна рассылка об изменении переменных на всё применение
    let _batch = platform::env_batch();
    // до шага PAC: после него по учёту уже не видно, что тот был потерян
    let leftovers = match platform::pac_leftover(c.relay_port) {
        true => i::adopt_leftovers(c.relay_port),
        false => Ok(()),
    };
    let mut msgs = apply_with(&mut Windows, c, relay_ready);
    msgs.extend(leftovers.err().map(|e| format!("Остатки прежних настроек: {e}")));
    crate::tools::stale::note(c.relay_port);
    msgs
}

fn apply_with(system: &mut impl System, c: &Config, relay_ready: bool) -> Vec<String> {
    let mut msgs = vec![];
    if c.system_pac && c.proxies.is_empty() {
        msgs.push("Сначала добавьте прокси.".into());
    } else if c.system_pac && !relay_ready {
        msgs.push("Локальный релей AIRoute не запущен, поэтому настройки системы не меняю.".into());
    }
    let e = effective(c, relay_ready);
    let mut add = |what: &str, r: Result<(), String>| {
        if let Err(err) = r {
            msgs.push(format!("{what}: {err}"));
        }
    };
    add(PAC_STEP, system.pac(&e));
    add("Claude Code", system.claude(&e));
    add("Старая обёртка codex", system.old_codex_wrapper());
    add("Codex CLI", system.codex(&e));
    if e.antigravity || system.antigravity_installed() {
        add("Antigravity", system.antigravity(&e));
    }
    add("Переменные окружения", system.env_vars(&e));
    msgs
}

/// Снимает системные правки на время, пока программа закрыта (настройки при этом помнятся).
/// Пустой ответ — вернулось всё; иначе в нём названо, что вернуть не удалось и почему.
pub fn suspend(c: &Config) -> Vec<String> {
    let msgs = apply_all(&effective(c, false), false);
    // после этого программа выходит, а программы должны узнать о возвращённых значениях
    platform::flush_env_notify(Duration::from_secs(5));
    msgs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProxyEntry;

    /// Система в памяти: записывает вызовы, отказывает там, где попросят.
    #[derive(Default)]
    struct Fake {
        calls: Vec<String>,
        fail: bool,
        antigravity: bool,
        /// Настоящий .env во временной папке: проверяется, что его снимает каждый путь выключения.
        dotenv: Option<(crate::dotenv::DotenvStore, crate::owned::Ledger)>,
    }
    impl Fake {
        fn step(&mut self, name: &str, on: bool) -> Result<(), String> {
            self.calls.push(format!("{name}={on}"));
            if self.fail { Err(format!("отказ {name}")) } else { Ok(()) }
        }
    }
    impl System for Fake {
        fn pac(&mut self, e: &Config) -> Result<(), String> { self.step("pac", e.system_pac) }
        fn claude(&mut self, e: &Config) -> Result<(), String> { self.step("claude", e.claude_code()) }
        fn old_codex_wrapper(&mut self) -> Result<(), String> { self.step("wrapper", false) }
        fn antigravity_installed(&mut self) -> bool { self.antigravity }
        fn antigravity(&mut self, e: &Config) -> Result<(), String> { self.step("antigravity", e.antigravity) }
        fn env_vars(&mut self, e: &Config) -> Result<(), String> { self.step("env", e.env_vars) }
        fn codex(&mut self, e: &Config) -> Result<(), String> {
            if let Some((s, l)) = &self.dotenv {
                i::sync_codex_env(s, l, e.codex_cli(), e.relay_port)?;
            }
            self.step("codex", e.codex_cli())
        }
    }

    fn all_on() -> Config {
        let proxy = crate::proxy::parse_proxy("127.0.0.1:1080").unwrap();
        Config { system_pac: true, antigravity: true, env_vars: true, relay_port: 18765,
                 proxies: vec![ProxyEntry { id: "p".into(), name: "p".into(), proxy }], ..Config::default() }
    }

    #[test]
    fn steps_go_in_order() {
        let mut s = Fake::default();
        assert!(apply_with(&mut s, &all_on(), true).is_empty());
        assert_eq!(s.calls, ["pac=true", "claude=true", "wrapper=false", "codex=true", "antigravity=true", "env=true"]);
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let mut s = Fake { fail: true, ..Default::default() };
        assert_eq!(apply_with(&mut s, &all_on(), true),
                   [&format!("{PAC_STEP}: отказ pac"), "Claude Code: отказ claude", "Старая обёртка codex: отказ wrapper", "Codex CLI: отказ codex",
                    "Antigravity: отказ antigravity", "Переменные окружения: отказ env"]);
    }

    #[test]
    fn relay_not_ready_releases_everything_and_skips_absent_antigravity() {
        let mut s = Fake::default();
        assert_eq!(apply_with(&mut s, &all_on(), false), ["Локальный релей AIRoute не запущен, поэтому настройки системы не меняю."]);
        assert_eq!(s.calls, ["pac=false", "claude=false", "wrapper=false", "codex=false", "env=false"]);
        let mut s = Fake { antigravity: true, ..Default::default() };
        assert_eq!(apply_with(&mut s, &Config { system_pac: true, ..Config::default() }, true), ["Сначала добавьте прокси."]);
        assert_eq!(s.calls, ["pac=false", "claude=false", "wrapper=false", "codex=false", "antigravity=false", "env=false"]);
    }

    /// Без главного выключателя снимается всё, даже если отдельные переключатели остались включёнными.
    #[test]
    fn main_switch_off_releases_every_connection() {
        let mut s = Fake { antigravity: true, ..Default::default() };
        assert!(apply_with(&mut s, &Config { system_pac: false, ..all_on() }, true).is_empty());
        assert_eq!(s.calls, ["pac=false", "claude=false", "wrapper=false", "codex=false", "antigravity=false", "env=false"]);
    }

    #[test]
    fn each_tool_follows_the_main_switch_and_its_group() {
        for (system_pac, claude, openai) in [(false, false, false), (false, true, true), (true, false, false), (true, true, false), (true, false, true), (true, true, true)] {
            let mut c = Config { system_pac, ..all_on() };
            c.groups.insert("claude".into(), claude);
            c.groups.insert("openai".into(), openai);
            assert_eq!((c.claude_code(), c.codex_cli()), (system_pac && claude, system_pac && openai), "{system_pac} {claude} {openai}");
        }
    }

    #[test]
    fn every_way_of_switching_off_releases_codex_env() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".codex")).unwrap();
        let file = dir.path().join(".codex").join(".env");
        std::fs::write(&file, "KEY=1\n").unwrap();
        let store = || crate::dotenv::DotenvStore { path: file.clone() };
        // учёт лежит на диске: после сбоя следующий запуск читает тот же
        let system = || Fake { dotenv: Some((store(), crate::owned::Ledger::at(dir.path().join("owned.json")))), ..Default::default() };
        let text = || std::fs::read_to_string(&file).unwrap();
        let on = Config { antigravity: false, env_vars: false, ..all_on() };
        let mut paused = on.clone();
        paused.power(false);
        let mut no_group = on.clone();
        no_group.groups.insert("openai".into(), false);
        let off = [
            ("выключили", Config { system_pac: false, ..on.clone() }, true),
            ("пауза главной кнопкой", paused, true),
            ("выключили группу", no_group, true),
            ("убрали последний прокси", Config { proxies: vec![], ..on.clone() }, true),
            ("выход и удаление программы", effective(&on, false), false),
            ("релей не поднялся после сбоя", on.clone(), false),
            ("загрузили настройки без подключения", on.merge_import(Config::default()).0, true),
        ];
        for (what, config, ready) in off {
            apply_with(&mut system(), &on, true);
            assert!(text().contains("HTTPS_PROXY=http://127.0.0.1:18765 # AIRoute"), "{what}: {}", text());
            apply_with(&mut system(), &config, ready);
            assert_eq!(text(), "KEY=1\n", "{what}");
        }
        // смена порта релея переписывает адрес
        apply_with(&mut system(), &on, true);
        apply_with(&mut system(), &Config { relay_port: 18800, ..on }, true);
        assert!(text().contains("HTTP_PROXY=http://127.0.0.1:18800 ") && !text().contains("18765"), "{}", text());
    }
}
