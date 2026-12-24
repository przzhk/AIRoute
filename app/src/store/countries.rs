//! Где выходил каждый прокси в последний раз: по стране его узнают в списке. Помнится между запусками.

use super::AppState;
use crate::kit::dom::remember;
use airoute_contract::LinkPhase;
use leptos::prelude::*;
use std::collections::BTreeMap;

const KEY: &str = "countries";

#[derive(Clone, Copy)]
pub struct Countries(RwSignal<BTreeMap<String, String>>);

/// «p1=NL p2=FI»: номера и коды без пробелов.
fn parse(text: &str) -> BTreeMap<String, String> {
    text.split(' ').filter_map(|pair| pair.split_once('=')).map(|(id, code)| (id.into(), code.into())).collect()
}

fn print(known: &BTreeMap<String, String>) -> String {
    known.iter().map(|(id, code)| format!("{id}={code}")).collect::<Vec<_>>().join(" ")
}

impl Countries {
    pub(super) fn new() -> Countries {
        #[cfg(feature = "demo")]
        let saved = Some("p1=NL p2=FI p3=DE".to_string());
        #[cfg(not(feature = "demo"))]
        let saved = crate::kit::dom::remembered(KEY);
        Countries(RwSignal::new(saved.map(|text| parse(&text)).unwrap_or_default()))
    }

    /// Запоминает страну, только когда связь проверена: до этого в состоянии может стоять страна прежнего прокси.
    pub(super) fn watch(self, app: AppState) {
        let now = app.pick(|s| {
            let s = s.filter(|s| s.link.phase == LinkPhase::Online && !s.country.is_empty())?;
            Some((s.active.clone()?, s.country.clone(), s.proxies.iter().map(|p| p.id.clone()).collect::<Vec<_>>()))
        });
        Effect::new(move |_| {
            let Some((id, country, all)) = now.get() else { return };
            if self.0.with_untracked(|known| known.get(&id) == Some(&country)) {
                return;
            }
            self.0.update(|known| {
                known.insert(id, country);
                known.retain(|id, _| all.contains(id));
            });
            remember(KEY, &self.0.with_untracked(print));
        });
    }

    pub fn of(self, id: &str) -> Option<String> {
        self.0.with(|known| known.get(id).cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_survive_a_restart() {
        let known = parse("a1=NL b2=FI");
        assert_eq!(known.get("b2").map(String::as_str), Some("FI"));
        assert_eq!(parse(&print(&known)), known);
        assert!(parse("").is_empty() && parse("мусор").is_empty());
    }
}
