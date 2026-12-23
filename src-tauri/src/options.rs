//! Какие настройки меняют окно и трей и что это значит для конфигурации. Здесь только правила, без системы.

use airoute_core::config::{self, Config};
use serde_json::Value;
use std::str::FromStr;

/// Имя настройки из set_option (app/src/ipc/api.ts).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum OptionName {
    Power,
    TogglePower,
    SystemPac,
    ClaudeCode,
    CodexCli,
    Antigravity,
    EnvVars,
    Failover,
    Notify,
    Protect,
    Freeze,
    SetupDone,
    AutoCheckMin,
    Theme,
    Autostart,
    Group(String),
    Preset(String),
}

impl FromStr for OptionName {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Ok(match name {
            "power" => Self::Power,
            "togglePower" => Self::TogglePower,
            "systemPAC" => Self::SystemPac,
            "claudeCode" => Self::ClaudeCode,
            "codexCLI" => Self::CodexCli,
            "antigravity" => Self::Antigravity,
            "envVars" => Self::EnvVars,
            "failover" => Self::Failover,
            "notify" => Self::Notify,
            "protect" => Self::Protect,
            "freeze" => Self::Freeze,
            "setupDone" => Self::SetupDone,
            "autoCheckMin" => Self::AutoCheckMin,
            "theme" => Self::Theme,
            "autostart" => Self::Autostart,
            _ => match (name.strip_prefix("group:"), name.strip_prefix("preset:")) {
                (Some(id), _) => Self::Group(id.into()),
                (_, Some(id)) => Self::Preset(id.into()),
                _ => return Err(format!("неизвестная настройка {name}")),
            },
        })
    }
}

impl OptionName {
    /// Включает подключение программ, а без прокси подключать нечего.
    fn needs_proxy(&self) -> bool {
        matches!(self, Self::Power | Self::TogglePower) || self.clears_pause()
    }

    /// Ручной переключатель отдельной интеграции: что было до паузы главной кнопкой, больше не важно.
    fn clears_pause(&self) -> bool {
        matches!(self, Self::SystemPac | Self::ClaudeCode | Self::CodexCli | Self::Antigravity | Self::EnvVars)
    }
}

/// Изменить конфигурацию одной настройкой. `active` — включён ли прокси сейчас (для togglePower),
/// `defaults` — что включить главной кнопкой в первый раз.
pub(crate) fn apply_option(
    c: &mut Config,
    option: &OptionName,
    value: &Value,
    active: impl FnOnce(&Config) -> bool,
    defaults: impl FnOnce() -> (bool, bool),
) -> Result<(), String> {
    // Состояние окна могло устареть во время запуска или восстановления.
    let on = if *option == OptionName::TogglePower { !active(c) } else { value.as_bool().unwrap_or(false) };
    if on && c.proxies.is_empty() && option.needs_proxy() {
        return Err("Сначала добавьте прокси.".into());
    }
    if option.clears_pause() {
        c.paused_integrations = None;
    }
    match option {
        OptionName::Power | OptionName::TogglePower => c.power(on, defaults),
        OptionName::SystemPac => c.system_pac = on,
        OptionName::ClaudeCode => c.claude_code = on,
        OptionName::CodexCli => c.codex_cli = on,
        OptionName::Antigravity => c.antigravity = on,
        OptionName::EnvVars => c.env_vars = on,
        OptionName::Failover => c.failover = on,
        OptionName::Notify => c.notify = on,
        OptionName::Protect => c.protect = on,
        OptionName::Freeze => c.freeze = on,
        OptionName::SetupDone => c.setup_done = on,
        OptionName::AutoCheckMin => c.auto_check_min = value.as_u64().unwrap_or(10).clamp(0, 1440) as u32,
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

/// Выключить всё подключение и забыть, что было до паузы: система вернётся, как была.
pub(crate) fn turn_everything_off(c: &mut Config) {
    c.paused_integrations = None;
    c.disable_integrations();
}

/// Разбирает поле «Свои адреса»: годные домены и то, что на адрес не похоже.
pub(crate) fn split_extra_domains(text: &str) -> (Vec<String>, Vec<String>) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use airoute_core::config::ProxyEntry;
    use airoute_core::proxy::Proxy;
    use serde_json::json;

    const NEEDS_PROXY: [&str; 7] = ["power", "togglePower", "systemPAC", "claudeCode", "codexCLI", "antigravity", "envVars"];

    fn with_proxy() -> Config {
        let proxy = Proxy { scheme: "http".into(), host: "10.0.0.1".into(), port: 80, user: String::new(), pass: String::new() };
        Config { proxies: vec![ProxyEntry { id: "p".into(), name: "n".into(), proxy }], active: "p".into(), ..Config::default() }
    }

    fn run_option(c: &mut Config, name: &str, value: Value, active: bool) -> Result<(), String> {
        apply_option(c, &name.parse()?, &value, |_| active, || (true, false))
    }

    #[test]
    fn switching_on_needs_a_proxy_but_switching_off_does_not() {
        for name in NEEDS_PROXY {
            let mut c = Config::default();
            let value = json!(true);
            assert_eq!(run_option(&mut c, name, value, false).unwrap_err(), "Сначала добавьте прокси.", "{name}");
            assert_eq!(c, Config::default(), "{name}");
        }
        for name in NEEDS_PROXY.into_iter().filter(|n| *n != "togglePower") {
            assert!(run_option(&mut Config::default(), name, json!(false), false).is_ok(), "{name}");
        }
        assert!(run_option(&mut Config::default(), "togglePower", Value::Null, true).is_ok());
        for name in ["failover", "notify", "protect", "freeze", "setupDone", "autostart", "group:claude", "preset:cursor"] {
            assert!(run_option(&mut Config::default(), name, json!(true), false).is_ok(), "{name}");
        }
    }

    #[test]
    fn simple_options_change_their_own_field() {
        type Get = fn(&Config) -> bool;
        let fields: [(&str, Get); 11] = [
            ("protect", |c| c.protect), ("freeze", |c| c.freeze),
            ("systemPAC", |c| c.system_pac), ("claudeCode", |c| c.claude_code), ("codexCLI", |c| c.codex_cli), ("antigravity", |c| c.antigravity),
            ("envVars", |c| c.env_vars), ("failover", |c| c.failover), ("notify", |c| c.notify), ("setupDone", |c| c.setup_done), ("autostart", |c| c.autostart),
        ];
        for (name, get) in fields {
            let mut c = with_proxy();
            run_option(&mut c, name, json!(true), false).unwrap();
            assert!(get(&c), "{name}");
            // всё, что не true, выключает
            run_option(&mut c, name, json!("true"), false).unwrap();
            assert!(!get(&c), "{name}");
        }
    }

    #[test]
    fn only_individual_integrations_forget_the_pause() {
        for name in ["systemPAC", "claudeCode", "codexCLI", "antigravity", "envVars", "failover", "notify", "setupDone", "autostart", "theme", "autoCheckMin", "group:claude"] {
            let mut c = Config { paused_integrations: Some([true; 4]), ..with_proxy() };
            run_option(&mut c, name, json!(false), false).unwrap();
            let kept = !matches!(name, "systemPAC" | "claudeCode" | "codexCLI" | "antigravity" | "envVars");
            assert_eq!(c.paused_integrations.is_some(), kept, "{name}");
        }
    }

    #[test]
    fn power_and_toggle() {
        let mut c = with_proxy();
        run_option(&mut c, "power", json!(true), false).unwrap();
        assert!(c.system_pac && c.claude_code && !c.codex_cli);
        // togglePower не смотрит на присланное значение
        run_option(&mut c, "togglePower", json!(true), true).unwrap();
        assert!(!c.system_pac && !c.claude_code && c.paused_integrations.is_some());
        run_option(&mut c, "togglePower", Value::Null, false).unwrap();
        assert!(c.system_pac && c.claude_code && c.paused_integrations.is_none());
    }

    #[test]
    fn check_interval_theme_and_lists() {
        let mut c = Config::default();
        for (value, minutes) in [(json!(5), 5), (json!(0), 0), (json!(100_000), 1440), (json!(-1), 10), (json!(2.5), 10), (json!("7"), 10), (Value::Null, 10)] {
            run_option(&mut c, "autoCheckMin", value.clone(), false).unwrap();
            assert_eq!(c.auto_check_min, minutes, "{value}");
        }
        run_option(&mut c, "theme", json!("dark"), false).unwrap();
        assert_eq!(c.theme, "dark");
        run_option(&mut c, "theme", json!(1), false).unwrap();
        assert_eq!(c.theme, "system");
        run_option(&mut c, "group:openai", json!(false), false).unwrap();
        run_option(&mut c, "preset:cursor", json!(true), false).unwrap();
        run_option(&mut c, "preset:", json!(true), false).unwrap();
        assert_eq!((c.groups["openai"], c.presets["cursor"], c.presets[""]), (false, true, true));
    }

    #[test]
    fn unknown_option_is_rejected() {
        for name in ["", "Power", "group", "preset", "relayPort"] {
            let mut c = Config::default();
            assert_eq!(run_option(&mut c, name, json!(true), false).unwrap_err(), format!("неизвестная настройка {name}"));
            assert_eq!(c, Config::default());
        }
    }

    #[test]
    fn extra_domains_are_split_and_bad_ones_reported() {
        let (list, bad) = split_extra_domains("https://A.com/x, b.org;c.net\r\n\n  плохо d_d  *.e.io:443");
        assert_eq!(list, ["a.com", "b.org", "c.net", "e.io"]);
        assert_eq!(bad, ["плохо", "d_d"]);
        assert_eq!(split_extra_domains(" \n,; "), (vec![], vec![]));
    }
}
