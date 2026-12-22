//! Переменные окружения пользователя (реестр) и оповещение программ об их изменении.

use super::util::{from_wide, wide};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::WindowsAndMessaging::{
    PeekMessageW, SendMessageTimeoutW, HWND_BROADCAST, MSG, PEEK_MESSAGE_REMOVE_TYPE, PM_NOREMOVE, QS_SENDMESSAGE, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};
use winreg::enums::{RegType, HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ};
use winreg::{RegKey, RegValue};

/// Значение переменной как оно лежит в реестре: None — её нет.
fn read(n: &str) -> Result<Option<RegValue>, String> {
    let k = match RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("не удалось прочитать переменные окружения: {e}")),
    };
    match k.get_raw_value(n) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("не удалось прочитать {n}: {e}")),
    }
}

fn decode(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&units).trim_end_matches('\0').to_string()
}

fn string_value(v: &str, vtype: RegType) -> RegValue {
    RegValue { bytes: wide(v).into_iter().flat_map(u16::to_le_bytes).collect(), vtype }
}

/// Переменная пользователя: None — её нет (а не пустая строка).
pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
    Ok(read(n)?.map(|v| decode(&v.bytes)))
}

/// PATH пользователя. Пусто, только если его действительно нет: по ошибке чтения его переписывать нельзя.
pub fn get_user_path() -> Result<String, String> {
    path_text(read("Path")?)
}

fn path_text(value: Option<RegValue>) -> Result<String, String> {
    match value {
        None => Ok(String::new()),
        Some(v) if matches!(v.vtype, REG_SZ | REG_EXPAND_SZ) => Ok(decode(&v.bytes)),
        Some(_) => Err("не удалось прочитать Path: значение не строка".into()),
    }
}

/// Есть ли в значении ссылка вида %ИМЯ%.
fn has_variable(v: &str) -> bool {
    let parts: Vec<&str> = v.split('%').collect();
    parts.len() > 2 && parts[1..parts.len() - 1].iter().any(|name| !name.is_empty())
}

/// Значение со ссылкой %ИМЯ% пишется как REG_EXPAND_SZ, иначе после восстановления она перестанет раскрываться.
fn env_value(v: &str) -> RegValue {
    string_value(v, if has_variable(v) { REG_EXPAND_SZ } else { REG_SZ })
}

fn environment_key() -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment").map(|(k, _)| k).map_err(|e| e.to_string())
}

/// Записать переменную или удалить (None) и оповестить программы.
fn write(k: &RegKey, n: &str, v: Option<RegValue>) -> std::io::Result<()> {
    let result = match v {
        Some(v) => k.set_raw_value(n, &v),
        None => match k.delete_value(n) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            x => x,
        },
    };
    NOTIFIER.changed();
    result
}

/// Записать переменную пользователя или удалить её (None). Пустая строка записывается как пустая.
pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
    write(&environment_key()?, n, v.map(env_value)).map_err(|e| format!("не удалось записать {n}: {e}"))
}

/// PATH всегда REG_EXPAND_SZ; пустой удаляется.
pub fn set_user_path(v: &str) -> Result<(), String> {
    let value = (!v.is_empty()).then(|| string_value(v, REG_EXPAND_SZ));
    write(&environment_key()?, "Path", value).map_err(|e| e.to_string())
}

pub fn expand_vars(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let source = wide(s);
    let mut buf = vec![0u16; 4096];
    // SAFETY: строка с нулём в конце живёт до конца вызова
    let n = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buf)) };
    if n == 0 || n as usize > buf.len() {
        return s.to_string();
    }
    from_wide(&buf)
}

// ---------- оповещение программ ----------

/// Рассылка об изменениях: одна на пачку и в отдельном потоке, чтобы окно не ждало чужие программы.
struct Notifier {
    send: fn(),
    state: Mutex<Pending>,
    cv: Condvar,
}

struct Pending {
    changed: bool,
    sending: bool,
    batches: u32,
    worker: bool,
}

impl Notifier {
    const fn new(send: fn()) -> Notifier {
        Notifier { send, state: Mutex::new(Pending { changed: false, sending: false, batches: 0, worker: false }), cv: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&'static self) {
        let mut s = self.lock();
        s.changed = true;
        if !s.worker {
            s.worker = true;
            std::thread::spawn(|| self.work());
        }
        self.cv.notify_all();
    }

    fn work(&self) {
        let mut s = self.lock();
        loop {
            while !s.changed || s.batches > 0 {
                s = self.cv.wait(s).unwrap_or_else(|e| e.into_inner());
            }
            s.changed = false;
            s.sending = true;
            drop(s);
            (self.send)();
            s = self.lock();
            s.sending = false;
            self.cv.notify_all();
        }
    }

    fn batch(&self) -> EnvBatch<'_> {
        self.lock().batches += 1;
        EnvBatch(self)
    }

    /// Ждёт, пока всё изменённое разослано, но не дольше max. true — дождались.
    fn flush(&self, max: Duration) -> bool {
        let end = Instant::now() + max;
        loop {
            let s = self.lock();
            if !s.changed && !s.sending {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            drop(self.cv.wait_timeout(s, Duration::from_millis(10)));
            answer_sent_messages();
        }
    }
}

/// Пока значение живо, изменения копятся; после — одна рассылка.
pub struct EnvBatch<'a>(&'a Notifier);

impl Drop for EnvBatch<'_> {
    fn drop(&mut self) {
        self.0.lock().batches -= 1;
        self.0.cv.notify_all();
    }
}

pub fn env_batch() -> EnvBatch<'static> {
    NOTIFIER.batch()
}

/// Дождаться рассылки перед выходом программы: вместе с процессом она оборвётся.
pub fn flush_env_notify(max: Duration) {
    NOTIFIER.flush(max);
}

static NOTIFIER: Notifier = Notifier::new(broadcast);

fn broadcast() {
    let area = w!("Environment");
    // SAFETY: строка статическая, ответ окон не нужен
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize), SMTO_ABORTIFHUNG, 3000, None);
    }
}

/// Рассылка идёт и окнам этой программы. Если ждёт их поток, он должен отвечать, иначе она простоит весь тайм-аут.
fn answer_sent_messages() {
    let mut message = MSG::default();
    // SAFETY: сообщения из очереди не забираются, обрабатываются только присланные другими потоками
    unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE | PEEK_MESSAGE_REMOVE_TYPE(QS_SENDMESSAGE.0 << 16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn variable_references_stay_expandable() {
        for v in ["%USERPROFILE%\\p", "http://%HOST%:1", "%ProgramFiles(x86)%"] {
            assert_eq!(env_value(v).vtype, REG_EXPAND_SZ, "{v}");
        }
        for v in ["http://127.0.0.1:18765", "localhost,127.0.0.1,::1", "", "100%", "%%"] {
            assert_eq!(env_value(v).vtype, REG_SZ, "{v}");
        }
        assert_eq!(env_value("a").bytes, [b'a', 0, 0, 0]);
    }

    #[test]
    fn path_is_empty_only_when_absent() {
        assert_eq!(path_text(None), Ok(String::new()));
        assert_eq!(path_text(Some(string_value(r"%A%;C:\b", REG_EXPAND_SZ))), Ok(r"%A%;C:\b".into()));
        assert_eq!(path_text(Some(string_value("x", REG_SZ))), Ok("x".into()));
        let number = RegValue { bytes: vec![1, 0, 0, 0], vtype: winreg::enums::REG_DWORD };
        assert_eq!(path_text(Some(number)), Err("не удалось прочитать Path: значение не строка".into()));
    }

    /// Свой рассыльщик на каждый тест: настоящие окна не трогаются.
    fn notifier(send: fn()) -> &'static Notifier {
        Box::leak(Box::new(Notifier::new(send)))
    }

    #[test]
    fn a_batch_of_changes_is_sent_once() {
        static SENT: AtomicU32 = AtomicU32::new(0);
        let n = notifier(|| {
            SENT.fetch_add(1, Ordering::SeqCst);
        });
        assert!(n.flush(Duration::ZERO), "без изменений ждать нечего");
        let batch = n.batch();
        for _ in 0..4 {
            n.changed();
        }
        assert!(!n.flush(Duration::from_millis(50)), "пока пачка открыта, не шлём");
        assert_eq!(SENT.load(Ordering::SeqCst), 0);
        drop(batch);
        assert!(n.flush(Duration::from_secs(5)));
        assert_eq!(SENT.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn flush_waits_for_the_send_but_no_longer_than_asked() {
        static SENT: AtomicU32 = AtomicU32::new(0);
        let n = notifier(|| {
            std::thread::sleep(Duration::from_millis(400));
            SENT.fetch_add(1, Ordering::SeqCst);
        });
        let started = Instant::now();
        n.changed();
        assert!(started.elapsed() < Duration::from_millis(200), "изменение не ждёт рассылки");
        assert!(!n.flush(Duration::from_millis(50)));
        assert!(n.flush(Duration::from_secs(5)));
        assert_eq!(SENT.load(Ordering::SeqCst), 1);
    }
}
