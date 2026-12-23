//! Очередь настроек. Команды, меняющие настройки, и щелчки по трею выполняются по одному, в порядке
//! поступления, в потоке "settings": поток окна не ждёт системных вызовов и не зависает.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Sender};
use tauri::{AppHandle, Manager};

type Job = Box<dyn FnOnce() + Send>;

/// Что увидит окно, если задание упало: сама паника уже записана в журнал.
const CRASHED: &str = "Внутренний сбой AIRoute. Подробности в журнале startup.log.";

pub(crate) struct SettingsQueue(Sender<Job>);

impl SettingsQueue {
    pub(crate) fn start() -> Self {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("settings".into())
            .spawn(move || {
                for job in rx {
                    // паника одного задания не должна оставить без ответа все следующие
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
            })
            .expect("не запустился поток настроек");
        SettingsQueue(tx)
    }

    /// Поставить в очередь и не ждать.
    pub(crate) fn post(&self, job: impl FnOnce() + Send + 'static) {
        let _ = self.0.send(Box::new(job));
    }

    /// Поставить в очередь и получить ответ. Место в очереди занимается сразу, а не при первом ожидании.
    pub(crate) fn run<T: Send + 'static>(&self, job: impl FnOnce() -> Result<T, String> + Send + 'static) -> impl std::future::Future<Output = Result<T, String>> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.post(move || {
            let _ = tx.send(job());
        });
        async move { rx.await.unwrap_or_else(|_| Err(CRASHED.into())) }
    }
}

/// Выполнить изменение настроек в потоке настроек и дождаться ответа.
pub(crate) async fn in_settings<T: Send + 'static>(app: AppHandle, job: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let handle = app.clone();
    let answer = app.state::<crate::state::AppState>().settings.run(move || job(&handle));
    answer.await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn jobs_run_one_by_one_in_order_on_the_settings_thread() {
        let queue = SettingsQueue::start();
        let seen = Arc::new(Mutex::new(vec![]));
        for i in 0..50 {
            let seen = seen.clone();
            queue.post(move || seen.lock().unwrap().push(i));
        }
        let name = tauri::async_runtime::block_on(queue.run(|| Ok(std::thread::current().name().map(str::to_string))));
        assert_eq!(name.unwrap().as_deref(), Some("settings"));
        assert_eq!(*seen.lock().unwrap(), (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn a_crashed_job_answers_with_an_error_and_the_queue_lives_on() {
        let queue = SettingsQueue::start();
        let crashed = queue.run(|| -> Result<(), String> { panic!("проверка") });
        let next = queue.run(|| Ok(1));
        assert_eq!(tauri::async_runtime::block_on(crashed), Err(CRASHED.to_string()));
        assert_eq!(tauri::async_runtime::block_on(next), Ok(1));
        assert_eq!(tauri::async_runtime::block_on(queue.run(|| Err::<(), _>("прокси не найден".to_string()))), Err("прокси не найден".to_string()));
    }
}
