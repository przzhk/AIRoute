//! Когда показан мастер первой настройки. Сам он открывается только при первом запуске.

use crate::ipc::api;
use crate::store::{quietly, Store};
use airoute_contract::OptionName;
use leptos::prelude::*;

#[derive(Clone, Copy)]
pub struct SetupWizard {
    pub shown: Memo<bool>,
    chosen: RwSignal<Option<bool>>,
    store: Store,
}

impl SetupWizard {
    pub fn open(self) {
        self.chosen.set(Some(true));
    }

    pub fn close(self) {
        self.chosen.set(Some(false));
        let app = self.store.app;
        quietly(api::set_option(OptionName::SetupDone, true), move |applied| app.publish(applied.state));
    }
}

pub fn use_setup_wizard() -> SetupWizard {
    let store = Store::get();
    let first = store.app.pick(|s| s.is_some_and(|s| !s.setup_done && s.proxies.is_empty()));
    let loaded = store.app.loaded();
    let chosen = RwSignal::new(None::<bool>);
    // решаем один раз: прокси появится уже на первом шаге
    Effect::new(move |_| {
        if loaded.get() && chosen.with_untracked(Option::is_none) {
            chosen.set(Some(first.get_untracked()));
        }
    });
    let shown = Memo::new(move |_| chosen.get().unwrap_or_else(|| first.get()));
    SetupWizard { shown, chosen, store }
}
