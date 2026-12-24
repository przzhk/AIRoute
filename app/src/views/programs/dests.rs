//! Куда можно включать прокси: четыре программы и остальные сервисы. Один список, без повторов.

use crate::kit::routing::other_services;
use airoute_contract::{AppView, Group, OptionName, State};

#[derive(Clone, Debug, PartialEq)]
pub struct Dest {
    pub option: OptionName,
    pub id: String,
    pub name: String,
    pub hint: String,
    pub domains: Vec<String>,
    /// Есть только у программ.
    pub app: Option<AppView>,
}

pub fn program_dests(st: &State) -> Vec<Dest> {
    st.apps
        .iter()
        .map(|app| {
            let option = app.id.route();
            let group = group_of(st, &option);
            Dest {
                id: app.id.as_str().into(),
                name: app.name.clone(),
                hint: group.map(|g| g.hint.clone()).unwrap_or_default(),
                domains: group.map(|g| g.domains.clone()).unwrap_or_default(),
                app: Some(app.clone()),
                option,
            }
        })
        .collect()
}

pub fn service_dests(st: &State) -> Vec<Dest> {
    other_services(st)
        .map(|(option, group)| Dest {
            option,
            id: group.id.clone(),
            name: group.name.clone(),
            hint: group.hint.clone(),
            domains: group.domains.clone(),
            app: None,
        })
        .collect()
}

fn group_of<'a>(st: &'a State, option: &OptionName) -> Option<&'a Group> {
    let (list, id) = match option {
        OptionName::Preset(id) => (&st.presets, id),
        OptionName::Group(id) => (&st.groups, id),
        _ => return None,
    };
    list.iter().find(|group| group.id == *id)
}
