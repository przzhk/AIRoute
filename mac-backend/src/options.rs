//! Copy of src-tauri/src/options.rs and the pure parts of its commands.

use airoute_contract::{OptionName, MAX_CHECK_MIN};
use airoute_core::config::{self, Config, ProxyEntry};
use airoute_core::proxy::{parse_link, parse_proxy, Proxy};
use serde_json::Value;

fn needs_proxy(option: &OptionName) -> bool {
    matches!(option, OptionName::TogglePower) || clears_pause(option)
}

fn clears_pause(option: &OptionName) -> bool {
    matches!(option, OptionName::Antigravity | OptionName::EnvVars)
}

pub fn apply_option(c: &mut Config, option: &OptionName, value: &Value, active: impl FnOnce(&Config) -> bool) -> Result<(), String> {
    let on = match value.as_bool() {
        None if *option == OptionName::TogglePower => !active(c),
        on => on.unwrap_or(false),
    };
    if on && c.proxies.is_empty() && needs_proxy(option) {
        return Err("Сначала добавьте прокси.".into());
    }
    if clears_pause(option) {
        c.paused_integrations = None;
    }
    match option {
        OptionName::TogglePower => c.power(on),
        OptionName::Antigravity => c.antigravity = on,
        OptionName::EnvVars => c.env_vars = on,
        OptionName::Failover => c.failover = on,
        OptionName::Notify => c.notify = on,
        OptionName::Protect => c.protect = on,
        OptionName::Freeze => c.freeze = on,
        OptionName::SetupDone => c.setup_done = on,
        OptionName::AutoCheckMin => c.auto_check_min = value.as_u64().unwrap_or(10).min(MAX_CHECK_MIN.into()) as u32,
        OptionName::Theme => c.theme = value.as_str().unwrap_or("system").to_string(),
        OptionName::Autostart => c.autostart = on,
        OptionName::Group(id) => {
            c.groups.insert(id.clone(), on);
        }
        OptionName::Preset(id) => {
            c.presets.insert(id.clone(), on);
        }
    }
    Ok(())
}

pub fn turn_everything_off(c: &mut Config) {
    c.paused_integrations = None;
    c.disable_integrations();
}

pub fn split_extra_domains(text: &str) -> (Vec<String>, Vec<String>) {
    let mut bad = vec![];
    let list = text
        .split(['\n', ',', ' ', ';', '\r'])
        .filter(|s| !s.trim().is_empty())
        .filter_map(|s| {
            let d = config::normalize_domain(s);
            if d.is_none() {
                bad.push(s.to_string());
            }
            d
        })
        .collect();
    (list, bad)
}

/// A proxy line and the name to save it under; an empty name is taken from the link, then numbered.
pub fn parse_new(raw: &str, name: &str) -> Result<(Proxy, String), String> {
    let p = parse_proxy(raw)?;
    let mut name = name.trim().to_string();
    if name.is_empty() {
        name = parse_link(&p.pass).and_then(Result::ok).map(|l| l.name).unwrap_or_default();
    }
    Ok((p, name))
}

pub fn add(c: &mut Config, p: Proxy, mut name: String) -> Result<(), String> {
    if name.is_empty() {
        name = format!("Прокси {}", c.proxies.len() + 1);
    }
    p.refuse_own_relay(c.relay_port)?;
    let id = config::new_id();
    c.proxies.push(ProxyEntry { id: id.clone(), name, proxy: p });
    if c.proxies.len() == 1 {
        c.active = id;
    }
    Ok(())
}

pub fn update(c: &mut Config, id: &str, parsed: Option<Proxy>, name: &str) -> Result<(), String> {
    let relay_port = c.relay_port;
    let e = c.proxies.iter_mut().find(|e| e.id == id).ok_or("прокси не найден")?;
    if let Some(p) = parsed {
        p.refuse_own_relay(relay_port)?;
        e.proxy = p;
    }
    if !name.trim().is_empty() {
        e.name = name.trim().to_string();
    }
    Ok(())
}

pub fn forget_proxy(c: &mut Config, id: &str) {
    c.proxies.retain(|e| e.id != id);
    if c.home_proxy == id || c.active == id {
        c.home_proxy.clear();
    }
    if c.active == id {
        c.active = c.proxies.first().map(|e| e.id.clone()).unwrap_or_default();
    }
    if c.proxies.is_empty() {
        turn_everything_off(c);
    }
}

pub fn choose(c: &mut Config, id: &str) -> Result<(), String> {
    if !c.proxies.iter().any(|e| e.id == id) {
        return Err("прокси не найден".into());
    }
    c.active = id.to_string();
    c.home_proxy.clear();
    Ok(())
}

pub fn move_proxy(c: &mut Config, id: &str, up: bool) {
    if let Some(i) = c.proxies.iter().position(|e| e.id == id) {
        let j = if up { i.checked_sub(1) } else { (i + 1 < c.proxies.len()).then_some(i + 1) };
        if let Some(j) = j {
            c.proxies.swap(i, j);
        }
    }
}

pub fn export_message(with_passwords: bool) -> &'static str {
    if with_passwords {
        "Настройки сохранены вместе с паролями, ключами и ссылками подключения. Храните файл в надёжном месте."
    } else {
        "Настройки сохранены без паролей и ссылок подключения."
    }
}
