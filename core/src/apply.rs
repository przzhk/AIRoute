//! Приводит систему в соответствие с настройками.
//!
//! Включает интеграции, только когда локальный релей готов принимать соединения.
//! Если релей не готов, все интеграции снимаются: система не должна указывать на неработающий порт.
//! Что ставить и что возвращать, решает учёт в owned.rs, поэтому чужие настройки не трогаются.

use crate::config::Config;
use crate::route::{build_pac, Rules};
use crate::{integrations as i, platform};
use std::time::Duration;

/// Какие интеграции должны быть включены с учётом готовности релея.
pub fn effective(c: &Config, relay_ready: bool) -> Config {
    let mut e = c.clone();
    if !relay_ready || c.proxies.is_empty() {
        e.disable_integrations();
    }
    e
}

/// Шаги применения. Отдельно от apply_with: порядок и тексты ошибок проверяются без настоящей системы.
trait System {
    fn pac(&mut self, e: &Config) -> Result<(), String>;
    fn claude(&mut self, e: &Config) -> Result<(), String>;
    fn codex(&mut self, e: &Config) -> Result<Option<String>, String>;
    fn antigravity_installed(&mut self) -> bool;
    fn antigravity(&mut self, e: &Config) -> Result<(), String>;
    fn env_vars(&mut self, e: &Config) -> Result<(), String>;
}

struct Windows;

impl System for Windows {
    fn pac(&mut self, e: &Config) -> Result<(), String> {
        // тело PAC — то же, что отдаёт релей: по нему видно, изменилось ли что-то для программ
        platform::set_system_pac(e.system_pac, e.relay_port, &build_pac(&Rules::new(e), e.relay_port))
    }
    fn claude(&mut self, e: &Config) -> Result<(), String> {
        i::set_claude_code(e.claude_code, e.relay_port)
    }
    fn codex(&mut self, e: &Config) -> Result<Option<String>, String> {
        i::set_codex_cli(e.codex_cli, e.relay_port)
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
    apply_with(&mut Windows, c, relay_ready)
}

fn apply_with(system: &mut impl System, c: &Config, relay_ready: bool) -> Vec<String> {
    let mut msgs = vec![];
    if c.any_feature() && c.proxies.is_empty() {
        msgs.push("Сначала добавьте прокси.".into());
    } else if c.any_feature() && !relay_ready {
        msgs.push("Локальный релей AIRoute не запущен, поэтому настройки системы не меняю.".into());
    }
    let e = effective(c, relay_ready);
    let mut add = |what: &str, r: Result<(), String>| {
        if let Err(err) = r {
            msgs.push(format!("{what}: {err}"));
        }
    };
    add("Автонастройка Windows", system.pac(&e));
    add("Claude Code", system.claude(&e));
    let mut note = None;
    add("Codex CLI", system.codex(&e).map(|n| note = n));
    if e.antigravity || system.antigravity_installed() {
        add("Antigravity", system.antigravity(&e));
    }
    add("Переменные окружения", system.env_vars(&e));
    msgs.extend(note);
    msgs
}

/// Снимает системные правки на время, пока программа закрыта (настройки при этом помнятся).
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
    }
    impl Fake {
        fn step(&mut self, name: &str, on: bool) -> Result<(), String> {
            self.calls.push(format!("{name}={on}"));
            if self.fail { Err(format!("отказ {name}")) } else { Ok(()) }
        }
    }
    impl System for Fake {
        fn pac(&mut self, e: &Config) -> Result<(), String> { self.step("pac", e.system_pac) }
        fn claude(&mut self, e: &Config) -> Result<(), String> { self.step("claude", e.claude_code) }
        fn codex(&mut self, e: &Config) -> Result<Option<String>, String> {
            self.step("codex", e.codex_cli).map(|_| e.codex_cli.then(|| "заметка".to_string()))
        }
        fn antigravity_installed(&mut self) -> bool { self.antigravity }
        fn antigravity(&mut self, e: &Config) -> Result<(), String> { self.step("antigravity", e.antigravity) }
        fn env_vars(&mut self, e: &Config) -> Result<(), String> { self.step("env", e.env_vars) }
    }

    fn all_on() -> Config {
        let proxy = crate::proxy::parse_proxy("127.0.0.1:1080").unwrap();
        Config { system_pac: true, claude_code: true, codex_cli: true, antigravity: true, env_vars: true, relay_port: 18765,
                 proxies: vec![ProxyEntry { id: "p".into(), name: "p".into(), proxy }], ..Config::default() }
    }

    #[test]
    fn order_and_codex_note_last() {
        let mut s = Fake::default();
        assert_eq!(apply_with(&mut s, &all_on(), true), ["заметка"]);
        assert_eq!(s.calls, ["pac=true", "claude=true", "codex=true", "antigravity=true", "env=true"]);
    }

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let mut s = Fake { fail: true, ..Default::default() };
        assert_eq!(apply_with(&mut s, &all_on(), true),
                   ["Автонастройка Windows: отказ pac", "Claude Code: отказ claude", "Codex CLI: отказ codex",
                    "Antigravity: отказ antigravity", "Переменные окружения: отказ env"]);
    }

    #[test]
    fn relay_not_ready_releases_everything_and_skips_absent_antigravity() {
        let mut s = Fake::default();
        assert_eq!(apply_with(&mut s, &all_on(), false), ["Локальный релей AIRoute не запущен, поэтому настройки системы не меняю."]);
        assert_eq!(s.calls, ["pac=false", "claude=false", "codex=false", "env=false"]);
        let mut s = Fake { antigravity: true, ..Default::default() };
        assert_eq!(apply_with(&mut s, &Config { env_vars: true, ..Config::default() }, true), ["Сначала добавьте прокси."]);
        assert_eq!(s.calls, ["pac=false", "claude=false", "codex=false", "antigravity=false", "env=false"]);
    }
}
