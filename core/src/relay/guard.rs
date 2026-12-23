//! Сторож автонастройки: второй процесс AIRoute. Пока программа работает, он только ждёт. Если она пропала (сбой,
//! «Снять задачу»), а Windows всё ещё указывает на её PAC, сторож занимает порт релея и отдаёт тот же PAC. Без него
//! браузер, открытый в это время, не получил бы файл и пошёл бы на сайты ИИ напрямую.
//! Сами сайты сторож не открывает: до следующего запуска программы они отвечают ошибкой прокси.

use super::{Callback, Relay};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::mpsc::unbounded_channel;

/// Подменяет пропавшую программу на порту `port`. `announced` — указывает ли Windows на PAC этого порта.
/// Возвращается, когда порт попросила новая копия программы (POST /quit), когда Windows больше не указывает
/// на этот PAC или когда порт уже занят другой копией.
pub fn stand_in(port: u16, announced: impl Fn() -> bool) {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() else { return };
    rt.block_on(async {
        let Some(listener) = claim(port, &announced).await else { return };
        let (asked, mut leave) = unbounded_channel();
        let silent: Callback = Arc::new(|_| {});
        let mut relay = Relay::new(port, silent);
        relay.pac_only = true;
        relay.on_quit = Some(Arc::new(move || {
            let _ = asked.send(());
        }));
        let serving = tokio::spawn(relay.serve(listener));
        while tokio::time::timeout(Duration::from_secs(1), leave.recv()).await.is_err() && announced() {}
        serving.abort();
        let _ = serving.await;
    });
    // уже начатые ответы успевают уйти
    rt.shutdown_timeout(Duration::from_millis(300));
}

/// Порт освобождается чуть позже, чем становится видно, что программы нет: пробуем часто, чтобы промежуток
/// без PAC был как можно короче.
async fn claim(port: u16, announced: &impl Fn() -> bool) -> Option<TcpListener> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) && announced() {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return Some(listener);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    None
}
