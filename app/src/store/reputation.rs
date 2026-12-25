//! Репутация адреса выхода. Живёт вместе с окном: закрытый лист не обрывает проверку.

use super::{quietly, Toasts};
use crate::ipc::api;
use airoute_contract::Reputation;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Copy)]
pub struct Reputations {
    pub known: RwSignal<Reputation>,
    pub checking: RwSignal<bool>,
    toasts: Toasts,
}

impl Reputations {
    pub(super) fn new(toasts: Toasts) -> Reputations {
        Reputations { known: RwSignal::new(Reputation::default()), checking: RwSignal::new(false), toasts }
    }

    /// Уже известное: программа только читает свой файл.
    pub fn load(self) {
        quietly(api::reputation(), move |known| self.known.set(known));
    }

    /// Спросить источники. Только по нажатию человека.
    pub fn check(self) {
        if self.checking.get_untracked() {
            return;
        }
        self.checking.set(true);
        spawn_local(async move {
            match api::check_reputation().await {
                Ok(known) => self.known.set(known),
                Err(e) => self.toasts.error(e),
            }
            self.checking.set(false);
        });
    }

    /// true, если ключ сохранён (пустой — убран).
    pub async fn set_key(self, key: String) -> bool {
        match api::set_reputation_key(key).await {
            Ok(known) => {
                self.known.set(known);
                true
            }
            Err(e) => {
                self.toasts.error(e);
                false
            }
        }
    }
}
