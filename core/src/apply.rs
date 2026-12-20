//! Приводит систему в соответствие с настройками.

use crate::config::Config;
use crate::{integrations as i, platform};

pub fn apply_all(c: &Config) -> Vec<String> {
    let mut msgs = vec![];
    let port = c.relay_port;
    let mut add = |what: &str, r: Result<(), String>| {
        if let Err(e) = r {
            msgs.push(format!("{what}: {e}"));
        }
    };
    if c.any_feature() && c.proxies.is_empty() {
        return vec!["Сначала добавьте прокси.".into()];
    }
    add("Автонастройка Windows", platform::set_system_pac(c.system_pac, port));
    add("Claude Code", i::set_claude_code(c.claude_code, port));
    let mut note = None;
    add("Codex CLI", i::set_codex_cli(c.codex_cli, port).map(|n| note = n));
    if c.antigravity || i::antigravity_installed() {
        add("Antigravity", i::set_antigravity(c.antigravity, port));
    }
    add("Переменные окружения", platform::set_env_vars(c.env_vars, port));
    msgs.extend(note);
    msgs
}

/// Выключает всё, что меняли, не трогая сохранённые прокси.
pub fn turn_off_everything(c: &mut Config) -> Vec<String> {
    c.system_pac = false;
    c.claude_code = false;
    c.codex_cli = false;
    c.antigravity = false;
    c.env_vars = false;
    let _ = c.save();
    let mut m = apply_all(c);
    match platform::restore_network() {
        Ok(s) => m.push(s),
        Err(e) => m.push(e),
    }
    m
}

/// Снимает системные правки на время, пока программа закрыта (настройки при этом помнятся).
pub fn suspend(c: &Config) {
    let mut off = c.clone();
    off.system_pac = false;
    off.claude_code = false;
    off.codex_cli = false;
    off.antigravity = false;
    off.env_vars = false;
    let _ = apply_all(&off);
}
