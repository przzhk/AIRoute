//! Извещения о том, что настройки прокси Windows могли измениться: реестр подключений и перемены сети.

use std::sync::OnceLock;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{RegNotifyChangeKeyValue, HKEY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
use winreg::RegKey;

/// Здесь WinINet держит настройки каждого подключения.
const CONNECTIONS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings\Connections";

/// Событие «сеть изменилась», пока кто-то слушает.
static NETWORK: OnceLock<isize> = OnceLock::new();

/// Перемена сети: возможно, появилось новое подключение.
pub(super) fn network_changed() {
    if let Some(&event) = NETWORK.get() {
        // SAFETY: событие создано ниже и живёт до конца процесса
        unsafe {
            let _ = SetEvent(HANDLE(event as *mut _));
        }
    }
}

/// Зовёт `on_change` из своего потока, когда меняются настройки подключений или сеть. Один раз за жизнь программы.
pub fn watch_proxy_settings(on_change: impl Fn() + Send + 'static) {
    // SAFETY: события без имени, сбрасываются сами; их описатели живут до конца процесса
    let events = unsafe { (CreateEventW(None, false, false, None), CreateEventW(None, false, false, None)) };
    let (Ok(registry), Ok(network)) = events else { return };
    if NETWORK.set(network.0 as isize).is_err() {
        return;
    }
    let (registry, network) = (registry.0 as isize, network.0 as isize);
    std::thread::spawn(move || {
        let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(CONNECTIONS, KEY_READ) else { return };
        let events = [HANDLE(registry as *mut _), HANDLE(network as *mut _)];
        // подписка одноразовая и взводится до on_change: изменение, сделанное во время неё, не пропадёт
        let arm = || {
            // SAFETY: ключ открыт, событие живо, поток подписки не завершается
            let _ = unsafe {
                RegNotifyChangeKeyValue(HKEY(key.raw_handle() as *mut _), true, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, Some(events[0]), true)
            };
        };
        // переписанное теми же байтами — не перемена: иначе чтение настроек, оставляющее след, зациклило бы поток
        let values = || key.enum_values().filter_map(Result::ok).map(|(name, v)| (name, v.bytes)).collect::<Vec<_>>();
        arm();
        let mut seen = values();
        loop {
            // SAFETY: оба описателя живы
            let woke = unsafe { WaitForMultipleObjects(&events, false, INFINITE) };
            if woke == WAIT_OBJECT_0 {
                arm();
                let now = values();
                if now == seen {
                    continue;
                }
                seen = now;
            } else if woke.0 != WAIT_OBJECT_0.0 + 1 {
                return;
            }
            on_change();
        }
    });
}
