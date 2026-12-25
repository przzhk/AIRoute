//! Состояние программы: подгружается при старте и обновляется событиями и ответами команд.

use super::quietly;
use crate::components::flag;
use crate::ipc::{api, listen};
use airoute_contract::State;
use leptos::prelude::*;
use std::sync::Arc;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

const POLL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub struct AppState {
    current: RwSignal<Option<Arc<State>>>,
    /// Номер последнего принятого состояния, даже если оно ничего не изменило.
    revision: StoredValue<u64>,
    /// Первое состояние, пока грузится флаг его страны.
    first: StoredValue<Option<State>>,
}

impl AppState {
    pub(super) fn new() -> AppState {
        AppState { current: RwSignal::new(None), revision: StoredValue::new(0), first: StoredValue::new(None) }
    }

    pub(super) fn watch(self) {
        let load = move || quietly(api::state(), move |state| self.publish(state));
        // сначала подписка, потом вопрос: перемена между ними иначе ждала бы опроса
        spawn_local(async move {
            listen("state", move |state| self.publish(state)).await;
            load();
        });
        set_interval(
            move || {
                if document().has_focus().unwrap_or(false) {
                    load();
                }
            },
            POLL,
        );
    }

    /// Новое состояние. Старое по номеру отбрасывается; отличающееся только номером ничего не перерисовывает.
    pub fn publish(self, mut next: State) {
        if next.revision < self.revision.get_value() {
            return;
        }
        let revision = next.revision;
        self.revision.set_value(revision);
        let Some(now) = self.current.get_untracked() else {
            return self.hold_first(next);
        };
        next.revision = now.revision;
        if next == *now {
            return;
        }
        next.revision = revision;
        self.current.set(Some(Arc::new(next)));
    }

    /// Первое состояние ждёт свой флаг: страна не мигает значком глобуса.
    fn hold_first(self, next: State) {
        let country = next.country.clone();
        let waiting = self.first.with_value(Option::is_some);
        self.first.set_value(Some(next));
        if waiting {
            return;
        }
        spawn_local(async move {
            flag::load(&country).await;
            self.current.set(self.first.try_update_value(Option::take).flatten().map(Arc::new));
        });
    }

    pub fn loaded(self) -> Memo<bool> {
        Memo::new(move |_| self.current.with(Option::is_some))
    }

    /// Состояние для страниц. Вызывать там, где оно уже загружено.
    pub fn provide(self) {
        provide_context(St(Signal::derive(move || self.current.get().expect("страница показана до состояния программы"))));
    }

    /// То же до загрузки: для полосы окна и темы.
    pub fn pick<T: PartialEq + Send + Sync + 'static>(self, read: impl Fn(Option<&State>) -> T + Send + Sync + 'static) -> Memo<T> {
        Memo::new(move |_| self.current.with(|state| read(state.as_deref())))
    }
}

/// Загруженное состояние программы внутри страниц.
#[derive(Clone, Copy)]
pub struct St(Signal<Arc<State>>);

impl St {
    /// Вызывать в теле компонента: обработчикам событий контекст уже не виден.
    pub fn get() -> St {
        expect_context()
    }

    /// Часть состояния: зависящее от неё перерисовывается, только когда она изменилась.
    pub fn pick<T: PartialEq + Send + Sync + 'static>(self, read: impl Fn(&State) -> T + Send + Sync + 'static) -> Memo<T> {
        Memo::new(move |_| self.with(&read))
    }

    pub fn with<T>(self, read: impl FnOnce(&State) -> T) -> T {
        self.0.with(|state| read(state))
    }

    /// Без подписки: для обработчиков нажатий.
    pub fn now(self) -> Arc<State> {
        self.0.get_untracked()
    }
}
