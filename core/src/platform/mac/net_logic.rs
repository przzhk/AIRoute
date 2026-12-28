//! Чистая часть извещений о сети и сне: слепок сети и разбор сообщений о питании.

use crate::platform::Signal;
use std::net::IpAddr;
use std::sync::Mutex;

/// Петля и адреса только для своей сети не говорят о пути наружу.
fn local(ip: &str) -> bool {
    match ip.split('%').next().unwrap_or(ip).parse() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.segments()[0] & 0xffc0 == 0xfe80,
        Err(_) => true,
    }
}

/// Слепок того, от чего зависит путь наружу. `primaries` — (семейство, интерфейс, узел) из State:/Network/Global,
/// `addresses` — (интерфейс, адрес). Второе значение — есть ли основной путь хоть в одном семействе.
pub fn snapshot(primaries: &[(&str, String, String)], addresses: &[(String, String)]) -> (Vec<String>, bool) {
    let mut seen: Vec<String> = primaries.iter().map(|(family, interface, router)| format!("route {family} {interface} {router}")).collect();
    seen.extend(addresses.iter().filter(|(_, ip)| !local(ip)).map(|(interface, ip)| format!("address {interface} {ip}")));
    seen.sort();
    seen.dedup();
    (seen, !primaries.is_empty())
}

/// Слепок, сравнение и сообщение идут под одним замком: иначе более старый слепок лёг бы последним.
pub fn changed_in<T: PartialEq>(last: &Mutex<T>, look: impl FnOnce() -> (T, bool), tell: impl FnOnce(bool)) {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    let (now, up) = look();
    if *last != now {
        *last = now;
        tell(up);
    }
}

// IOKit/IOMessage.h
const CAN_SLEEP: u32 = 0xe000_0270;
const WILL_SLEEP: u32 = 0xe000_0280;
const HAS_POWERED_ON: u32 = 0xe000_0300;

/// Что сообщить и надо ли ответить системе разрешением (без ответа она ждёт 30 секунд).
pub fn power_action(message: u32) -> (Option<Signal>, bool) {
    match message {
        CAN_SLEEP => (None, true),
        WILL_SLEEP => (Some(Signal::Suspend), true),
        HAS_POWERED_ON => (Some(Signal::Resume), false),
        _ => (None, false),
    }
}
