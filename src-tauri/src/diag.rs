//! Журналы и защита от молчаливых падений.

use airoute_core::config;
use std::io::Write;

/// Где лежит журнал запуска: показывается в окнах с ошибками.
pub(crate) fn startup_log_path() -> String {
    config::app_dir().join("startup.log").display().to_string()
}

/// Журнал запуска: пишется с первых строк main, ещё до окна и настроек.
pub fn startup_log(s: &str) {
    let line = format!("{} [{}] {s}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), std::process::id());
    for p in [config::app_dir().join("startup.log"), std::env::temp_dir().join("AIRoute-startup.log")] {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = f.write_all(line.as_bytes());
            break;
        }
    }
}

/// Окно с ошибкой Windows (работает даже без окна программы и без WebView2).
pub fn error_box(title: &str, text: &str) {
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
    startup_log(&format!("АВАРИЯ: {what}, код 0x{code:08X}"));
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
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::log_path()) {
        let _ = writeln!(f, "{} {s}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

/// Приёмник сообщений для релея и sing-box.
pub(crate) fn log_message(s: String) {
    log_line(&s)
}
