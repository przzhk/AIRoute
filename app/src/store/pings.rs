//! Ответы прокси на разовую проверку. Живут до закрытия окна: их показывают и список, и выбор прокси.

use super::Toasts;
use crate::ipc::api;
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ping {
    Waiting,
    Ok(u64),
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Pings(RwSignal<HashMap<String, Ping>>);

impl Pings {
    pub(super) fn new() -> Pings {
        Pings(RwSignal::new(HashMap::new()))
    }

    pub fn of(self, id: &str) -> Option<Ping> {
        self.0.with(|all| all.get(id).cloned())
    }

    /// Проверить один прокси. С сообщением об ошибке, если спросили именно про него.
    pub fn ask(self, id: String, tell: Option<Toasts>) {
        if self.0.with_untracked(|all| all.get(&id) == Some(&Ping::Waiting)) {
            return;
        }
        self.0.update(|all| drop(all.insert(id.clone(), Ping::Waiting)));
        spawn_local(async move {
            let answer = match api::ping(id.clone()).await {
                Ok(ms) => Ping::Ok(ms),
                Err(e) => {
                    if let Some(toasts) = tell {
                        toasts.error(e.clone());
                    }
                    Ping::Failed(e)
                }
            };
            self.0.update(|all| drop(all.insert(id, answer)));
        });
    }

    pub fn waiting(self) -> bool {
        self.0.with(|all| all.values().any(|p| *p == Ping::Waiting))
    }
}
