//! Приводит систему в соответствие с настройками.
//!
//! Включает интеграции, только когда локальный релей готов принимать соединения.
//! Если релей не готов, все интеграции снимаются: система не должна указывать на неработающий порт.
//! Что ставить и что возвращать, решает учёт в owned.rs, поэтому чужие настройки не трогаются.

use crate::config::Config;
use crate::{integrations as i, platform};

/// Какие интеграции должны быть включены с учётом готовности релея.
pub fn effective(c: &Config, relay_ready: bool) -> Config {
    let mut e = c.clone();
    if !relay_ready || c.proxies.is_empty() {
        e.system_pac = false;
        e.claude_code = false;
        e.codex_cli = false;
        e.antigravity = false;
        e.env_vars = false;
    }
    e
}

pub fn apply_all(c: &Config, relay_ready: bool) -> Vec<String> {
    let mut msgs = vec![];
    if c.any_feature() && c.proxies.is_empty() {
        msgs.push("Сначала добавьте прокси.".into());
    } else if c.any_feature() && !relay_ready {
        msgs.push("Локальный релей AIRoute не запущен, поэтому настройки системы не меняю.".into());
    }
    let e = effective(c, relay_ready);
    let port = e.relay_port;
    let mut add = |what: &str, r: Result<(), String>| {
        if let Err(err) = r {
            msgs.push(format!("{what}: {err}"));
        }
    };
    add("Автонастройка Windows", platform::set_system_pac(e.system_pac, port));
    add("Claude Code", i::set_claude_code(e.claude_code, port));
    let mut note = None;
    add("Codex CLI", i::set_codex_cli(e.codex_cli, port).map(|n| note = n));
    if e.antigravity || i::antigravity_installed() {
        add("Antigravity", i::set_antigravity(e.antigravity, port));
    }
    add("Переменные окружения", i::set_env_vars(e.env_vars, port));
    msgs.extend(note);
    msgs
}

/// Выключает все интеграции в настройках (прокси остаются) и возвращает систему как было.
pub fn turn_off_everything() -> Result<(Config, Vec<String>), String> {
    let (c, _) = Config::update(|c| {
        c.paused_integrations = None;
        c.system_pac = false;
        c.claude_code = false;
        c.codex_cli = false;
        c.antigravity = false;
        c.env_vars = false;
        Ok(())
    })?;
    let mut m = apply_all(&c, false);
    match platform::restore_network(c.relay_port) {
        Ok(s) => m.push(s),
        Err(e) => m.push(format!("Автонастройка Windows: {e}")),
    }
    Ok((c, m))
}

/// Снимает системные правки на время, пока программа закрыта (настройки при этом помнятся).
pub fn suspend(c: &Config) -> Vec<String> {
    apply_all(&effective(c, false), false)
}
