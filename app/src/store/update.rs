//! Найденное обновление и ход его загрузки. Программа присылает «есть версия» один раз,
//! и открытые позже «Настройки» должны об этом знать.

use crate::ipc::{api, on};
use airoute_contract::{Release, UpdateProgress};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateState {
    pub found: Option<Release>,
    pub percent: Option<u8>,
    /// Нажали «Обновить»; при удаче программа перезапустится, не ответив.
    pub installing: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Updates {
    now: RwSignal<UpdateState>,
    listening: StoredValue<bool>,
}

impl Updates {
    pub(super) fn new() -> Updates {
        Updates { now: RwSignal::new(UpdateState::default()), listening: StoredValue::new(false) }
    }

    /// Подписывается, когда об обновлениях впервые спросили: мини-окно о них не говорит.
    pub fn now(self) -> Signal<UpdateState> {
        if !self.listening.get_value() {
            self.listening.set_value(true);
            on("update", move |found| self.now.update(|u| u.found = Some(found)));
            on("update_progress", move |UpdateProgress { percent }| self.now.update(|u| u.percent = percent));
        }
        self.now.into()
    }

    /// Что ответила кнопка «Проверить»: идущую загрузку это не трогает.
    pub fn note_found(self, found: Option<Release>) {
        self.now.update(|u| {
            if !u.installing {
                u.found = found;
                u.error = None;
            }
        });
    }

    /// Скачать и установить обновление. Ход и причина неудачи видны в панели, где бы её ни открыли.
    pub fn start(self) {
        self.now.update(|u| {
            u.installing = true;
            u.percent = None;
            u.error = None;
        });
        spawn_local(async move {
            if let Err(e) = api::install_update().await {
                self.now.update(|u| {
                    u.installing = false;
                    u.percent = None;
                    u.error = Some(e);
                });
            }
        });
    }
}
