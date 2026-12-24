//! Установка Claude Code и Codex CLI. Живёт вне страниц: человек может уйти в другой раздел,
//! а ход и ошибка должны ждать его там, где он нажал «Установить».

use super::{quietly, Store};
use crate::ipc::{api, on};
use airoute_contract::{InstallProgress, Stage, Tool};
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
    jobs: RwSignal<HashMap<Tool, Job>>,
    listening: StoredValue<bool>,
}

impl Installs {
    pub(super) fn new() -> Installs {
        Installs { jobs: RwSignal::new(HashMap::new()), listening: StoredValue::new(false) }
    }

    /// Что сейчас с установкой инструмента; None — её нет.
    pub fn job(self, tool: Tool) -> Memo<Option<Job>> {
        self.listen();
        Memo::new(move |_| self.jobs.with(|jobs| jobs.get(&tool).cloned()))
    }

    fn listen(self) {
        if self.listening.get_value() {
            return;
        }
        self.listening.set_value(true);
        on("install", move |InstallProgress { tool, stage, percent }| {
            self.jobs.update(|jobs| match jobs.get(&tool) {
                Some(Job::Failed(_)) => {}
                job => {
                    let cancelling = matches!(job, Some(Job::Running { cancelling: true, .. }));
                    jobs.insert(tool, Job::Running { stage, percent, cancelling });
                }
            });
        });
    }

    fn running(self, tool: Tool) -> bool {
        self.jobs.with_untracked(|jobs| matches!(jobs.get(&tool), Some(Job::Running { .. })))
    }

    pub fn install(self, tool: Tool, store: Store) {
        self.listen();
        if self.running(tool) {
            return;
        }
        self.jobs.update(|jobs| {
            jobs.insert(tool, Job::Running { stage: Stage::Prepare, percent: None, cancelling: false });
        });
        spawn_local(async move {
            match api::install_tool(tool).await {
                Ok(()) => {
                    // состояние с «установлен» берём до того, как убрать линию: иначе мелькнёт «не установлен»
                    if let Ok(state) = api::state().await {
                        store.app.publish(state);
                    }
                    self.forget(tool);
                    store.toasts.ok(format!("{} установлен и подключён", tool.name()));
                }
                Err(e) if e.to_lowercase().contains("отменен") => self.forget(tool),
                Err(e) => self.jobs.update(|jobs| {
                    jobs.insert(tool, Job::Failed(e));
                }),
            }
        });
    }

    pub fn cancel(self, tool: Tool) {
        if !self.running(tool) {
            return;
        }
        self.jobs.update(|jobs| {
            if let Some(Job::Running { cancelling, .. }) = jobs.get_mut(&tool) {
                *cancelling = true;
            }
        });
        quietly(api::cancel_install(tool), |()| {});
    }

    fn forget(self, tool: Tool) {
        self.jobs.update(|jobs| {
            jobs.remove(&tool);
        });
    }
}
