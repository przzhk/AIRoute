//! Всё, что окно знает и чем живёт между экранами. Одно на окно, раздаётся через контекст Leptos.
//! Подписки на события оформляются один раз и не снимаются: окно либо живёт, либо убрано из памяти целиком.

mod app_state;
mod attempt;
mod checks;
mod clock;
mod countries;
mod installs;
mod link_events;
mod native;
mod pings;
mod reputation;
mod server;
mod speed;
mod stale;
mod toasts;
mod update;

pub use app_state::{AppState, St};
pub use attempt::Attempt;
pub use checks::Checks;
pub use clock::Clock;
pub use countries::Countries;
pub use installs::{Installs, Job};
pub use link_events::LinkEvents;
pub use native::Native;
pub use pings::{Ping, Pings};
pub use reputation::Reputations;
pub use server::{Fields, Removal, Screen, ServerSetup, Work};
pub use speed::Speed;
pub use stale::Stale;
pub use toasts::{ToastItem, ToastKind, Toasts};
pub use update::Updates;

use crate::ipc::{api, on};
use airoute_contract::{Applied, LatencyPoint, OptionName, Stats};
use leptos::prelude::*;
use std::future::Future;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::spawn_local;

/// Сколько замеров задержки помнится: 10 минут по одному в 5 секунд.
const LATENCY_POINTS: usize = 120;

#[derive(Clone, Copy)]
pub struct Store {
    pub app: AppState,
    pub toasts: Toasts,
    pub clock: Clock,
    /// Задержка за последние 10 минут.
    pub latency: RwSignal<Vec<LatencyPoint>>,
    /// Трафик: программа присылает его каждые 2 секунды.
    pub stats: RwSignal<Option<Stats>>,
    pub link_events: LinkEvents,
    pub installs: Installs,
    pub update: Updates,
    pub native: Native,
    pub countries: Countries,
    pub pings: Pings,
    pub reputation: Reputations,
    pub stale: Stale,
    pub attempt: Attempt,
    pub server: ServerSetup,
    pub speed: Speed,
}

impl Store {
    pub fn new() -> Store {
        let (app, toasts, pings) = (AppState::new(), Toasts::new(), Pings::new());
        let store = Store {
            app,
            toasts,
            clock: Clock::new(),
            latency: RwSignal::new(vec![]),
            stats: RwSignal::new(None),
            link_events: LinkEvents::new(),
            installs: Installs::new(),
            update: Updates::new(),
            native: Native::new(),
            countries: Countries::new(),
            pings,
            reputation: Reputations::new(toasts),
            stale: Stale::new(),
            attempt: Attempt::new(),
            server: ServerSetup::new(app, toasts, pings),
            speed: Speed::new(toasts),
        };
        store.app.watch();
        store.countries.watch(store.app);
        store.stale.watch(store.app);
        store.watch_latency();
        on("stats", move |stats| store.show_stats(stats));
        store
    }

    /// Хранилище этого окна. Вызывать в теле компонента: обработчикам событий контекст уже не виден.
    pub fn get() -> Store {
        expect_context()
    }

    fn watch_latency(self) {
        let latency = self.latency;
        quietly(api::latency(), move |points| latency.set(points));
        on("latency", move |point| {
            latency.update(|points| {
                if points.len() == LATENCY_POINTS {
                    points.remove(0);
                }
                points.push(point);
            });
        });
    }

    /// Прежние цифры ничего не перерисовывают.
    fn show_stats(self, next: Stats) {
        if self.stats.with_untracked(|now| now.as_ref() != Some(&next)) {
            self.stats.set(Some(next));
        }
    }

    /// Спросить трафик сейчас, не дожидаясь очередного события.
    pub fn reload_stats(self) {
        quietly(api::stats(), move |stats| self.show_stats(stats));
    }

    /// Выполнить действие, обновить состояние и показать сообщения. Ошибку показывает сам и возвращает None.
    pub async fn run(self, action: impl Future<Output = Result<Applied, String>>) -> Option<Applied> {
        match action.await {
            Ok(applied) => {
                self.toasts.reply(self.app, &applied);
                Some(applied)
            }
            Err(e) => {
                self.toasts.error(e);
                None
            }
        }
    }

    /// То же без ожидания ответа: для обработчиков нажатий.
    pub fn start(self, action: impl Future<Output = Result<Applied, String>> + 'static) {
        spawn_local(async move {
            self.run(action).await;
        });
    }

    pub fn set_option(self, name: OptionName, value: impl Into<JsValue>) {
        self.start(api::set_option(name, value.into()));
    }

    /// Действие по нажатию, об удаче которого сказать нечего: о неудаче говорим всё равно.
    pub fn press<T: 'static>(self, request: impl Future<Output = Result<T, String>> + 'static, then: impl FnOnce(T) + 'static) {
        spawn_local(async move {
            match request.await {
                Ok(value) => then(value),
                Err(e) => self.toasts.error(e),
            }
        });
    }

    /// Действие, которое отвечает фразой для человека: показать её или ошибку. true, если получилось.
    pub async fn announce(self, action: impl Future<Output = Result<String, String>>) -> bool {
        match action.await {
            Ok(text) => {
                self.toasts.ok(text);
                true
            }
            Err(e) => {
                self.toasts.error(e);
                false
            }
        }
    }
}

/// Фоновый запрос: не получилось — не беда и человеку об этом не говорим.
pub fn quietly<T: 'static>(request: impl Future<Output = Result<T, String>> + 'static, then: impl FnOnce(T) + 'static) {
    spawn_local(async move {
        if let Ok(value) = request.await {
            then(value);
        }
    });
}
