//! Журналы и защита от молчаливых падений.

use airoute_core::owned::write_atomic;
use airoute_core::{config, lock};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Где лежит журнал запуска: показывается в окнах с ошибками.
pub(crate) fn startup_log_path() -> String {
    config::app_dir().join("startup.log").display().to_string()
}

/// Журнал запуска: пишется с первых строк main, ещё до окна и настроек.
pub(crate) fn startup_log(s: &str) {
    write_startup(s, append);
}

/// Журнал запуска прикладывают к обращениям: имя пользователя Windows в нём ни к чему.
fn nameless(text: &str, profile: Option<&str>) -> String {
    match profile.filter(|p| !p.is_empty()) {
        Some(profile) => text.replace(profile, "%USERPROFILE%"),
        None => text.into(),
    }
}

fn write_startup(s: &str, write: fn(&Path, &str) -> std::io::Result<()>) {
    let s = nameless(s, std::env::var("USERPROFILE").ok().as_deref());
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

/// Запуск дошёл до конца: дальнейшая паника главного потока — уже не «не запустился».
pub(crate) static STARTED: AtomicBool = AtomicBool::new(false);
/// Сторож работает и после сбоя запустит программу снова.
pub(crate) static GUARDED: AtomicBool = AtomicBool::new(false);

/// Окно о сбое держит мёртвый процесс, пока его не закроют, а вместе с ним и перезапуск сторожем. Поэтому оно нужно,
/// только когда перезапустить некому.
fn box_needed(guarded: bool, restarts_left: bool) -> bool {
    !(guarded && restarts_left)
}

fn crash_box(title: &str, text: &str) {
    #[cfg(any(windows, target_os = "macos"))]
    let restarts_left = airoute_core::freeze::restarts_left();
    #[cfg(not(any(windows, target_os = "macos")))]
    let restarts_left = false;
    if box_needed(GUARDED.load(Ordering::SeqCst), restarts_left) {
        error_box(title, text);
    }
}

/// Окно с ошибкой от самой системы (работает даже без окна программы и без WebView2).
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
    // с AIROUTE_HOME работают проверки: им окно на экране не нужно
    #[cfg(target_os = "macos")]
    if std::env::var_os("AIROUTE_HOME").is_none() {
        alert(title, text);
    }
}

/// Извещение CoreFoundation: не требует ни окна, ни цикла событий, ни главного потока.
#[cfg(target_os = "macos")]
fn alert(title: &str, text: &str) {
    use std::ffi::c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFUserNotificationDisplayAlert(
            timeout: f64,
            flags: usize,
            icon: *const c_void,
            sound: *const c_void,
            localization: *const c_void,
            header: *const c_void,
            message: *const c_void,
            default_button: *const c_void,
            alternate_button: *const c_void,
            other_button: *const c_void,
            response: *mut usize,
        ) -> i32;
    }
    // NSString и CFString — один и тот же объект
    let (title, text) = (objc2_foundation::NSString::from_str(title), objc2_foundation::NSString::from_str(text));
    let as_cf = |s: &objc2_foundation::NSString| std::ptr::from_ref(s).cast::<c_void>();
    let none = std::ptr::null();
    let mut response = 0;
    // SAFETY: строки живут до конца вызова, остальное не задано; 0 — значок «стоп»
    unsafe { CFUserNotificationDisplayAlert(0.0, 0, none, none, none, as_cf(&title), as_cf(&text), none, none, none, &mut response) };
}

/// Отметка о сбое для сторожа (кода выхода программы macOS ему не отдаёт).
#[cfg(target_os = "macos")]
mod marker {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStringExt;
    use std::sync::OnceLock;

    static PATH: OnceLock<CString> = OnceLock::new();

    /// Только то, что можно в обработчике сигнала.
    pub(super) fn leave() {
        if let Some(path) = PATH.get() {
            // SAFETY: строка с нулём в конце живёт всю программу
            unsafe {
                let file = libc::open(path.as_ptr(), libc::O_CREAT | libc::O_WRONLY, 0o600);
                if file >= 0 {
                    libc::close(file);
                }
            }
        }
    }

    extern "C" fn on_fatal(signal: libc::c_int) {
        leave();
        // дальше — как без нас: отчёт о сбое делает система
        // SAFETY: обе функции разрешены в обработчике сигнала
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }

    pub(super) fn install() {
        let Ok(path) = CString::new(airoute_core::freeze::crash_marker().into_os_string().into_vec()) else { return };
        let _ = PATH.set(path);
        // SAFETY: структура заполнена до вызова; обработчик делает только разрешённое
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_fatal as extern "C" fn(libc::c_int) as usize;
            // свой стек нужен при переполнении основного
            action.sa_flags = libc::SA_ONSTACK;
            libc::sigemptyset(&mut action.sa_mask);
            for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP] {
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }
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
    crash_box(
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
    #[cfg(target_os = "macos")]
    marker::install();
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
            #[cfg(target_os = "macos")]
            marker::leave();
            let title = if STARTED.load(Ordering::SeqCst) { "AIRoute: ошибка" } else { "AIRoute не запустился" };
            crash_box(title, &format!("{msg}\n\nПодробности в журнале:\n{}", startup_log_path()));
        }
    }));
}

/// Строка в service.log. В startup.log идут только этапы запуска, сбои и паники: в обычных сообщениях есть адрес
/// прокси и имена сайтов, и они вытесняли бы этапы запуска из журнала.
pub(crate) fn log_line(s: &str) {
    log_into(&config::log_path(), s);
}

fn log_into(path: &Path, s: &str) {
    let _ = append(path, &format!("{} {s}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
}

/// Приёмник сообщений для релея и sing-box.
pub(crate) fn log_message(s: String) {
    log_line(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_log_holds_no_user_name() {
        let line = r"=== запуск AIRoute · C:\Users\Name\AppData\Local\AIRoute\airoute.exe";
        assert_eq!(nameless(line, Some(r"C:\Users\Name")), r"=== запуск AIRoute · %USERPROFILE%\AppData\Local\AIRoute\airoute.exe");
        assert_eq!(nameless(line, Some("")), line);
    }

    /// Было: каждая строка релея с адресом прокси и именами сайтов уходила и в startup.log.
    #[test]
    fn ordinary_messages_go_to_one_journal() {
        let d = tempfile::tempdir().unwrap();
        log_into(&d.path().join("service.log"), "CONNECT claude.ai: нет связи");
        assert!(std::fs::read_to_string(d.path().join("service.log")).unwrap().ends_with("нет связи\n"));
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn the_crash_box_does_not_delay_the_restart() {
        assert!(!box_needed(true, true), "сторож перезапустит: ждать человека незачем");
        assert!(box_needed(false, true) && box_needed(true, false), "запускать некому: сказать о сбое");
    }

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
