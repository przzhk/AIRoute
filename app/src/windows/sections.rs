//! Разделы главного окна.

use crate::components::ico::Icon;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Home,
    Proxies,
    Apps,
    Settings,
}

impl Tab {
    /// В порядке меню: этот же порядок у Ctrl+1 … Ctrl+4.
    pub const ALL: [Tab; 4] = [Tab::Home, Tab::Proxies, Tab::Apps, Tab::Settings];

    pub fn id(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Proxies => "proxies",
            Tab::Apps => "apps",
            Tab::Settings => "settings",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::Home => "Главная",
            Tab::Proxies => "Прокси",
            Tab::Apps => "Программы",
            Tab::Settings => "Настройки",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Tab::Home => Icon::HOME,
            Tab::Proxies => Icon::SERVERS,
            Tab::Apps => Icon::APPS,
            Tab::Settings => Icon::SETTINGS,
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn by_id(id: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|tab| tab.id() == id)
    }
}
