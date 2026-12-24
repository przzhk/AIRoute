//! Замер скорости по кнопке; последний результат помнится между запусками.

use crate::ipc::api;
use crate::kit::dom::{remember, remembered};
use crate::store::Store;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

const KEY: &str = "speed";

#[derive(Clone, Copy)]
pub struct Speed {
    /// Мбит/с.
    pub mbit: RwSignal<Option<f64>>,
    pub measuring: RwSignal<bool>,
    store: Store,
}

/// Вызывать в теле компонента.
pub fn use_speed() -> Speed {
    let last = remembered(KEY).and_then(|value| value.parse().ok());
    Speed { mbit: RwSignal::new(last), measuring: RwSignal::new(false), store: Store::get() }
}

impl Speed {
    pub fn measure(self) {
        self.measuring.set(true);
        spawn_local(async move {
            match api::run_speed().await {
                Ok(mbit) => {
                    // запоминается, даже если страницу уже закрыли
                    remember(KEY, &mbit.to_string());
                    self.mbit.try_set(Some(mbit));
                }
                Err(e) => self.store.toasts.error(e),
            }
            self.measuring.try_set(false);
        });
    }
}
