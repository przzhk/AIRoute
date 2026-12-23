//! Процесс-сторож: `airoute.exe --pac-guard`. Что он делает после сбоя программы, описано в airoute_core::relay::guard.

use crate::diag::{log_line, startup_log};
use crate::state::lock;
use airoute_core::config::Config;
use airoute_core::relay::{guard_serves, request_quit, stand_in};
use airoute_core::{apply, platform};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
struct Guard {
    process: Option<Child>,
    /// О неудаче сказано: сторож релея пробует снова каждые пять секунд.
    failed: bool,
}

static GUARD: Mutex<Guard> = Mutex::new(Guard { process: None, failed: false });

/// Запускает сторожа, если он ещё не работает.
pub(crate) fn keep() {
    let mut guard = lock(&GUARD);
    if guard.process.as_mut().is_some_and(|p| matches!(p.try_wait(), Ok(None))) {
        return;
    }
    let started = std::env::current_exe().and_then(|exe| {
        // Конец канала stdin держит только эта программа: как бы она ни закрылась, Windows закроет канал, и сторож это увидит
        Command::new(exe).arg("--pac-guard").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    });
    if let Err(e) = &started {
        if !guard.failed {
            log_line(&format!("сторож автонастройки не запустился: {e}"));
        }
    }
    guard.failed = started.is_err();
    guard.process = started.ok();
}

/// Программа закрывается штатно, настройки уже возвращены: сторож видит это и уходит. Его exe не должен мешать
/// установщику, поэтому недолго ждём. Если вернуть PAC не удалось, сторож останется и будет его отдавать.
pub(crate) fn dismiss() {
    let Some(mut process) = lock(&GUARD).process.take() else { return };
    drop(process.stdin.take());
    let started = Instant::now();
    while matches!(process.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Просит сторожа, оставшегося после сбоя, вернуть порт: у программ в настройках записан именно он.
pub(crate) fn take_port_back(port: u16, token: &str) {
    if port > 0 && !port_free(port) && guard_serves(port) && request_quit(port, token) {
        startup_log("сторож вернул порт релея");
        wait_port(port);
    }
}

fn port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Ждёт, пока прежний слушатель отпустит порт.
pub(crate) fn wait_port(port: u16) {
    let started = Instant::now();
    while port > 0 && !port_free(port) && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Режим --pac-guard.
pub fn run_pac_guard() {
    // ввода не бывает: чтение заканчивается вместе с программой
    let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
    let port = Config::load().unwrap_or_default().relay_port;
    let announced = move || platform::pac_active(port);
    if !announced() {
        return;
    }
    startup_log(&format!("программа закрылась, не вернув настройки: сторож отдаёт файл автонастройки на порту {port}"));
    platform::on_session_end(|| {
        for m in apply::suspend(&Config::load().unwrap_or_default()) {
            startup_log(&format!("сторож, конец сеанса Windows: {m}"));
        }
    });
    stand_in(port, announced);
    startup_log("сторож закончил работу");
}
