//! Журналы и защита от молчаливых падений.

use airoute_core::owned::write_atomic;
use airoute_core::{config, lock};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;

/// Где лежит журнал запуска: показывается в окнах с ошибками.
pub(crate) fn startup_log_path() -> String {
    config::app_dir().join("startup.log").display().to_string()
}

/// Журнал запуска: пишется с первых строк main, ещё до окна и настроек.
pub(crate) fn startup_log(s: &str) {
    write_startup(s, append);
}

fn write_startup(s: &str, write: fn(&Path, &str) -> std::io::Result<()>) {
    let line = format!("{} [{}] {s}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), std::process::id());
    for p in [config::app_dir().join("startup.log"), std::env::temp_dir().join("AIRoute-startup.log")] {
        if write(&p, &line).is_ok() {
            break;
        }
    }
}

/// Журнал больше этого обрезается до последних JOURNAL_KEEP байт.
const JOURNAL_LIMIT: u64 = 1024 * 1024;
const JOURNAL_KEEP: u64 = JOURNAL_LIMIT / 2;

/// Дописывает строку в журнал и не даёт ему расти без конца.
fn append(path: &Path, line: &str) -> std::io::Result<()> {
    // пока один поток обрезает файл, строки других потерялись бы
    static WRITING: Mutex<()> = Mutex::new(());
    let _guard = lock(&WRITING);
    append_only(path, line)?;
    if std::fs::metadata(path)?.len() > JOURNAL_LIMIT {
        let _ = keep_tail(path);
    }
    Ok(())
}

fn append_only(path: &Path, line: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let _ = f.write_all(line.as_bytes());
    Ok(())
}

/// Оставляет в журнале последние целые строки.
fn keep_tail(path: &Path) -> Result<(), String> {
    let mut tail = vec![];
    let mut read = || {
        let mut f = std::fs::File::open(path)?;
        f.seek(SeekFrom::End(-(JOURNAL_KEEP as i64)))?;
        f.read_to_end(&mut tail)
    };
    read().map_err(|e| e.to_string())?;
    let first = tail.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
    write_atomic(path, &tail[first..])
}

/// Окно с ошибкой Windows (работает даже без окна программы и без WebView2).
pub(crate) fn error_box(title: &str, text: &str) {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(h: isize, text: *const u16, cap: *const u16, t: u32) -> i32;
        }
        let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (t, c) = (w(text), w(title));
        unsafe {
            MessageBoxW(0, t.as_ptr(), c.as_ptr(), 0x10 | 0x0004_0000);
        }
    }
    #[cfg(not(windows))]
    eprintln!("{title}: {text}");
}

#[cfg(windows)]
unsafe extern "system" fn on_crash(info: *const *const u32) -> i32 {
    // EXCEPTION_POINTERS -> EXCEPTION_RECORD: первым полем идёт код исключения
    let code = if info.is_null() || (*info).is_null() { 0 } else { *(*info) };
    let what = match code {
        0xC000_0005 => "обращение к недоступной памяти",
        0xC000_00FD => "переполнение стека",
        0xC000_0409 => "аварийная остановка",
        0xC000_0135 => "не найдена DLL",
        _ => "сбой",
    };
    // без замка: авария могла случиться, пока его держит этот же поток
    write_startup(&format!("АВАРИЯ: {what}, код 0x{code:08X}"), append_only);
    error_box(
        "AIRoute аварийно закрылся",
        &format!("{what} (код 0x{code:08X}).\n\nЖурнал: {}", startup_log_path()),
    );
    1 // EXCEPTION_EXECUTE_HANDLER
}

/// Любая паника записывается в журнал и показывается окном, а не закрывает программу молча.
pub fn install_crash_guard() {
    #[cfg(windows)]
    unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetUnhandledExceptionFilter(f: Option<unsafe extern "system" fn(*const *const u32) -> i32>) -> usize;
        }
        SetUnhandledExceptionFilter(Some(on_crash));
    }
    startup_log(&format!(
        "=== запуск AIRoute {} · {} · аргументы: {:?}",
        env!("CARGO_PKG_VERSION"),
        std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        std::env::args().skip(1).collect::<Vec<_>>()
    ));
    std::panic::set_hook(Box::new(|info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "неизвестная ошибка".into());
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        startup_log(&format!("ПАНИКА в потоке {thread}: {msg} ({at})"));
        // фоновые задачи не роняют программу и не показывают окна; главный поток — показывает
        if thread == "main" {
            error_box(
                "AIRoute не запустился",
                &format!("{msg}\n\nПодробности в журнале:\n{}", startup_log_path()),
            );
        }
    }));
}

/// Строка в оба журнала: startup.log и service.log.
pub(crate) fn log_line(s: &str) {
    startup_log(s);
    let _ = append(&config::log_path(), &format!("{} {s}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
}

/// Приёмник сообщений для релея и sing-box.
pub(crate) fn log_message(s: String) {
    log_line(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Было: startup.log и service.log росли без ограничения.
    #[test]
    fn journal_stays_small_and_keeps_the_latest_lines() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("startup.log");
        // журнал, выросший у прежних версий
        std::fs::write(&p, "старая строка\n".repeat(200_000)).unwrap();
        for i in 0..5000 {
            append(&p, &format!("строка {i} {}\n", "x".repeat(400))).unwrap();
            assert!(std::fs::metadata(&p).unwrap().len() <= 1024 * 1024 + 500, "строка {i}");
        }
        let text = std::fs::read_to_string(&p).unwrap();
        let numbers: Vec<usize> = text.lines().map(|l| l.split(' ').nth(1).unwrap().parse().unwrap()).collect();
        assert_eq!(*numbers.last().unwrap(), 4999);
        assert!(numbers.len() > 1000, "остаётся достаточно строк для разбора: {}", numbers.len());
        assert!(numbers.windows(2).all(|w| w[1] == w[0] + 1), "строки целые и подряд");
    }
}
