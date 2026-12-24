//! Какие программы и сервисы идут через прокси.

use airoute_contract::{AppId, AppView, Group, OptionName, State};
use std::collections::HashMap;

/// Имя программы в адресах, ключах списков и названиях картинок.
pub fn app_key(id: AppId) -> &'static str {
    match id {
        AppId::Claude => "claude",
        AppId::ChatGpt => "chatgpt",
        AppId::Antigravity => "antigravity",
        AppId::Cursor => "cursor",
    }
}

pub fn is_routed(state: &State, option: &OptionName) -> bool {
    match option {
        OptionName::Preset(id) => state.presets_on.get(id) == Some(&true),
        OptionName::Group(id) => state.groups_on.get(id) == Some(&true),
        _ => false,
    }
}

pub fn is_installed(app: &AppView, installed: &HashMap<AppId, bool>) -> bool {
    app.running || installed.get(&app.id) != Some(&false)
}

/// «Ещё сервисы»: всё, что выбирается помимо программ. Cursor — программа и стоит в их списке.
pub fn other_services(state: &State) -> impl Iterator<Item = (OptionName, &Group)> {
    let groups = state.groups.iter().filter(|g| g.id == "other").map(|g| (OptionName::Group(g.id.clone()), g));
    let presets = state.presets.iter().filter(|p| p.id != "cursor").map(|p| (OptionName::Preset(p.id.clone()), p));
    groups.chain(presets)
}
