//! Настройки, которые меняются командой set_option.

use std::fmt;
use std::str::FromStr;

/// Имя настройки. Значение у всех да/нет, кроме AutoCheckMin (минуты) и Theme. TogglePower без значения переключает.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionName {
    TogglePower,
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
    /// Основной набор адресов.
    Group(String),
    /// Дополнительный набор адресов.
    Preset(String),
}

impl fmt::Display for OptionName {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::TogglePower => "togglePower",
            Self::Antigravity => "antigravity",
            Self::EnvVars => "envVars",
            Self::Failover => "failover",
            Self::Notify => "notify",
            Self::Protect => "protect",
            Self::Freeze => "freeze",
            Self::SetupDone => "setupDone",
            Self::AutoCheckMin => "autoCheckMin",
            Self::Theme => "theme",
            Self::Autostart => "autostart",
            Self::Group(id) => return write!(f, "group:{id}"),
            Self::Preset(id) => return write!(f, "preset:{id}"),
        })
    }
}

impl FromStr for OptionName {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Ok(match name {
            "togglePower" => Self::TogglePower,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_read_back() {
        use OptionName::*;
        for option in [TogglePower, Antigravity, EnvVars, Failover, Notify, Protect, Freeze, SetupDone, AutoCheckMin, Theme, Autostart, Group("claude".into()), Preset("cursor".into())] {
            assert_eq!(option.to_string().parse(), Ok(option));
        }
    }
}
