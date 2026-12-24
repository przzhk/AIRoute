//! Данные, которые программа собирает долго: держим последнюю копию и раздаём её всем экранам.

use crate::ipc::api;
use airoute_contract::AppId;
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Copy)]
pub struct Native {
    icons: RwSignal<HashMap<AppId, String>>,
    installed: RwSignal<HashMap<AppId, bool>>,
    /// Первый запрос уже ушёл: второй экран ждёт его, а не заставляет программу собирать всё заново.
    asked: StoredValue<bool>,
}

impl Native {
    pub(super) fn new() -> Native {
        Native { icons: RwSignal::new(HashMap::new()), installed: RwSignal::new(HashMap::new()), asked: StoredValue::new(false) }
    }

    /// Настоящие значки программ (извлекаются из их exe на этом компьютере).
    pub fn icons(self) -> Signal<HashMap<AppId, String>> {
        self.ensure();
        self.icons.into()
    }

    /// Какие программы установлены. Пока ответа нет, ключа нет.
    pub fn installed(self) -> Signal<HashMap<AppId, bool>> {
        self.ensure();
        self.installed.into()
    }

    fn ensure(self) {
        if self.asked.get_value() {
            return;
        }
        self.asked.set_value(true);
        // порознь: что установлено, известно сразу, а значки достаются долго
        spawn_local(self.load_installed());
        spawn_local(self.load_icons(false));
    }

    /// Перечитать всё заново: человек мог поставить программу.
    pub async fn refresh(self) {
        self.load_installed().await;
        self.load_icons(true).await;
    }

    async fn load_installed(self) {
        if let Ok(more) = api::installed_apps().await {
            self.installed.update(|all| all.extend(more));
        }
    }

    async fn load_icons(self, refresh: bool) {
        if let Ok(more) = api::app_icons(refresh).await {
            self.icons.update(|all| all.extend(more));
        }
    }
}
