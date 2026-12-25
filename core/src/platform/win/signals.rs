//! Извещения Windows о сети и сне. Обработчик вызывается из системных потоков; о засыпании — синхронно, и Windows
//! ждёт его возврата: этого хватает, чтобы закрыть заслонку и заморозить программы.

use super::process::Snapshot;
use crate::lock;
use crate::platform::{KnownApp, APPS};
use crate::platform::Signal;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIpForwardTable2, GetUnicastIpAddressTable, NotifyRouteChange2, NotifyUnicastIpAddressChange, MIB_IPFORWARD_ROW2, MIB_IPFORWARD_TABLE2,
    MIB_NOTIFICATION_TYPE, MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_INET};
use windows::Win32::System::Power::{PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS};
use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND};

type Handler = Box<dyn Fn(Signal) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();
/// Как выглядела сеть в прошлый раз: Windows извещает и о пустяках, сообщать надо только о переменах.
static LAST: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn tell(signal: Signal) {
    if let Some(f) = HANDLER.get() {
        f(signal);
    }
}

/// Подписывается на извещения; один раз за жизнь программы, отписываться не нужно.
pub fn watch_signals(f: impl Fn(Signal) + Send + Sync + 'static) {
    if HANDLER.set(Box::new(f)).is_err() {
        return;
    }
    let (now, up) = network();
    *lock(&LAST) = now;
    if !up {
        tell(Signal::Network { up });
    }
    // SAFETY: обработчики — обычные функции программы, описатели не нужны: подписка живёт до конца процесса
    unsafe {
        let mut route = HANDLE::default();
        let _ = NotifyRouteChange2(AF_UNSPEC, Some(on_route), std::ptr::null(), false, &mut route);
        let mut address = HANDLE::default();
        let _ = NotifyUnicastIpAddressChange(AF_UNSPEC, Some(on_address), None, false, &mut address);
        // Windows хранит указатель на параметры, пока жива подписка
        let parameters = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(on_power), Context: std::ptr::null_mut() }));
        let mut registration = std::ptr::null_mut();
        let _ = PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, HANDLE((parameters as *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS).cast()), &mut registration);
    }
}

unsafe extern "system" fn on_route(_: *const c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
    changed();
}

unsafe extern "system" fn on_address(_: *const c_void, _: *const MIB_UNICASTIPADDRESS_ROW, _: MIB_NOTIFICATION_TYPE) {
    changed();
}

unsafe extern "system" fn on_power(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
    match kind {
        PBT_APMSUSPEND => tell(Signal::Suspend),
        PBT_APMRESUMEAUTOMATIC => tell(Signal::Resume),
        _ => {}
    }
    0
}

fn changed() {
    changed_in(&LAST, network, |up| {
        super::watch::network_changed();
        tell(Signal::Network { up });
    });
}

/// Извещения о маршрутах и адресах приходят своими потоками. Слепок, сравнение и сообщение идут под одним замком:
/// иначе более старый слепок лёг бы последним, и на рабочей сети так и осталось бы «нет сети».
fn changed_in(last: &Mutex<Vec<String>>, look: impl FnOnce() -> (Vec<String>, bool), tell: impl FnOnce(bool)) {
    let mut last = lock(last);
    let (now, up) = look();
    if *last != now {
        *last = now;
        tell(up);
    }
}

/// SAFETY: вызывающий передаёт адрес из таблицы Windows.
unsafe fn address(a: &SOCKADDR_INET) -> Option<std::net::IpAddr> {
    match a.si_family {
        AF_INET => Some(std::net::Ipv4Addr::from(a.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()).into()),
        AF_INET6 => Some(std::net::Ipv6Addr::from(a.Ipv6.sin6_addr.u.Byte).into()),
        _ => None,
    }
}

/// Слепок того, от чего зависит путь наружу: адреса и маршруты по умолчанию (у VPN это половинки 0/1 и 128/1).
/// Второе значение — есть ли такой маршрут хоть один.
fn network() -> (Vec<String>, bool) {
    let mut seen = vec![];
    let mut up = false;
    // SAFETY: таблицы выделяет Windows, читаются в пределах NumEntries и освобождаются FreeMibTable
    unsafe {
        let mut routes: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        if GetIpForwardTable2(AF_UNSPEC, &mut routes).is_ok() {
            let rows = std::slice::from_raw_parts((*routes).Table.as_ptr(), (*routes).NumEntries as usize);
            for row in rows.iter().filter(|r| r.DestinationPrefix.PrefixLength <= 1 && !r.Loopback) {
                // маршрут через следующий узел или через сам туннель
                let Some(to) = address(&row.DestinationPrefix.Prefix) else { continue };
                if to.is_multicast() {
                    continue;
                }
                up = true;
                let next = address(&row.NextHop).map_or_else(String::new, |a| a.to_string());
                seen.push(format!("route {} {to}/{} {next}", row.InterfaceIndex, row.DestinationPrefix.PrefixLength));
            }
            FreeMibTable(routes.cast());
        } else {
            up = true;
        }
        let mut addresses: *mut MIB_UNICASTIPADDRESS_TABLE = std::ptr::null_mut();
        if GetUnicastIpAddressTable(AF_UNSPEC, &mut addresses).is_ok() {
            let rows = std::slice::from_raw_parts((*addresses).Table.as_ptr(), (*addresses).NumEntries as usize);
            for row in rows {
                let Some(ip) = address(&row.Address) else { continue };
                let local = match ip {
                    std::net::IpAddr::V4(ip) => ip.is_loopback() || ip.is_link_local(),
                    std::net::IpAddr::V6(ip) => ip.is_loopback() || ip.segments()[0] & 0xffc0 == 0xfe80,
                };
                if !local {
                    seen.push(format!("address {} {ip}", row.InterfaceIndex));
                }
            }
            FreeMibTable(addresses.cast());
        }
    }
    seen.sort();
    (seen, up)
}

/// Запущена ли хоть одна программа ИИ. В отличие от `running_apps` считаются и одноимённые инструменты командной
/// строки: от этого зависит только то, как часто проверять связь.
pub fn ai_running() -> bool {
    let snapshot = Snapshot::take();
    APPS.iter().any(|a| snapshot.runs(&KnownApp { cli_namesake: false, ..*a }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Только чтение таблиц этого компьютера: два слепка подряд совпадают.
    #[test]
    fn the_network_snapshot_is_stable() {
        assert_eq!(network(), network());
    }

    #[test]
    fn a_slow_older_look_at_the_network_is_not_told_last() {
        let (last, told) = (Mutex::new(vec![]), Mutex::new(vec![]));
        let (looking, started) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            s.spawn(|| {
                let older = || {
                    looking.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    (vec!["старая".to_string()], false)
                };
                changed_in(&last, older, |up| lock(&told).push(up));
            });
            started.recv().unwrap();
            changed_in(&last, || (vec!["новая".to_string()], true), |up| lock(&told).push(up));
        });
        assert_eq!(*lock(&told), [false, true]);
        assert_eq!(*lock(&last), ["новая"]);
    }

    #[test]
    fn subscribing_does_not_fail() {
        watch_signals(|_| {});
        changed();
    }
}
