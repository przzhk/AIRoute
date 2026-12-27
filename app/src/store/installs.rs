//! Установка программ по кнопке. Живёт вне страниц: человек может уйти в другой раздел или закончить настройку,
//! а ход и ошибка должны ждать его там, где он нажал «Установить».

use super::{quietly, Store};
use crate::ipc::{api, on};
use airoute_contract::{AppId, AppOffer, InstallProgress, Installable, Stage};
use leptos::prelude::*;
use std::collections::HashMap;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Running { stage: Stage, percent: Option<u8>, cancelling: bool },
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Installs {
    jobs: RwSignal<HashMap<Installable, Job>>,
    /// Как поставить программы с окнами на этом компьютере.
    offers: RwSignal<Vec<AppOffer>>,
    started: StoredValue<bool>,
}

impl Installs {
    pub(super) fn new() -> Installs {
        Installs { jobs: RwSignal::new(HashMap::new()), offers: RwSignal::new(Vec::new()), started: StoredValue::new(false) }
    }

    /// Что сейчас с установкой; None — её нет.
    pub fn job(self, target: Installable) -> Memo<Option<Job>> {
        self.start();
        Memo::new(move |_| self.jobs.with(|jobs| jobs.get(&target).cloned()))
    }

    /// Идёт ли установка или ждёт повтора после ошибки. Для вычислений: читает с подпиской.
    pub fn pending(self, target: Installable) -> bool {
        self.jobs.with(|jobs| jobs.contains_key(&target))
    }

    pub fn offer(self, app: AppId) -> Memo<Option<AppOffer>> {
        self.start();
        Memo::new(move |_| self.offers.with(|offers| offers.iter().find(|o| o.id == app).copied()))
    }

    fn start(self) {
        if self.started.get_value() {
            return;
        }
        self.started.set_value(true);
        quietly(api::app_offers(), move |offers| self.offers.set(offers));
        on("install", move |InstallProgress { target, stage, percent }| {
            self.jobs.update(|jobs| match jobs.get(&target) {
                Some(Job::Failed(_)) => {}
                job => {
                    let cancelling = matches!(job, Some(Job::Running { cancelling: true, .. }));
                    jobs.insert(target, Job::Running { stage, percent, cancelling });
                }
            });
        });
    }

    fn running(self, target: Installable) -> bool {
        self.jobs.with_untracked(|jobs| matches!(jobs.get(&target), Some(Job::Running { .. })))
    }

    pub fn install(self, target: Installable, name: String, store: Store) {
        self.start();
        if self.running(target) {
            return;
        }
        self.jobs.update(|jobs| {
            jobs.insert(target, Job::Running { stage: Stage::Prepare, percent: None, cancelling: false });
        });
        spawn_local(async move {
            let done = api::install_tool(target).await;
            if done.as_ref().is_err_and(|e| e.to_lowercase().contains("отменен")) {
                return self.forget(target);
            }
            // свежие сведения берём до того, как убрать линию: иначе мелькнёт «не установлен»
            // помощник Antigravity без переменных Windows ходит напрямую: «подключён» было бы неправдой
            let mut helper_direct = false;
            if let Ok(state) = api::state().await {
                helper_direct = target == Installable::App(AppId::Antigravity) && !state.env_vars;
                store.app.publish(state);
            }
            if let Installable::App(_) = target {
                store.native.refresh().await;
            }
            match done {
                Ok(()) => {
                    self.forget(target);
                    store.toasts.ok(format!("{name} установлен{}", if helper_direct { "" } else { " и подключён" }));
                }
                // программа встала, но не подключилась: кнопка установки ей больше не нужна
                Err(e) if matches!(target, Installable::App(app) if store.native.installed().with_untracked(|all| all.get(&app) == Some(&true))) => {
                    self.forget(target);
                    store.toasts.error(e);
                }
                Err(e) => self.jobs.update(|jobs| {
                    jobs.insert(target, Job::Failed(e));
                }),
            }
        });
    }

    pub fn cancel(self, target: Installable) {
        if !self.running(target) {
            return;
        }
        self.jobs.update(|jobs| {
            if let Some(Job::Running { cancelling, .. }) = jobs.get_mut(&target) {
                *cancelling = true;
            }
        });
        quietly(api::cancel_install(target), |()| {});
    }

    fn forget(self, target: Installable) {
        self.jobs.update(|jobs| {
            jobs.remove(&target);
        });
    }
}
