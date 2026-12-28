//! Сеть и сон (WP1). Обработчик вызывается из своих потоков; о засыпании — синхронно, и macOS ждёт его возврата.

#[path = "net_logic.rs"]
mod logic;

use crate::lock;
use crate::platform::Signal;
use system_configuration::core_foundation::array::CFArray;
use system_configuration::core_foundation::base::{CFType, TCFType};
use system_configuration::core_foundation::dictionary::CFDictionary;
use system_configuration::core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop, CFRunLoopSource, CFRunLoopSourceRef};
use system_configuration::core_foundation::string::CFString;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use system_configuration::dynamic_store::{SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext};

type Handler = Box<dyn Fn(Signal) + Send + Sync>;

static HANDLER: OnceLock<Handler> = OnceLock::new();
static LAST: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Связь с корнем питания для ответа о засыпании.
static ROOT: AtomicU32 = AtomicU32::new(0);

const ADDRESS_KEYS: &str = "State:/Network/(Interface|Service)/[^/]+/IPv[46]";
const GLOBAL_KEYS: &str = "State:/Network/Global/IPv[46]";

fn tell(signal: Signal) {
    if let Some(f) = HANDLER.get() {
        f(signal);
    }
}

fn dictionary(store: &SCDynamicStore, key: &str) -> Option<CFDictionary> {
    let value = store.get(key)?;
    // SAFETY: список свойств — объект CF; берём свою ссылку
    unsafe { CFType::wrap_under_get_rule(value.as_CFTypeRef()) }.downcast::<CFDictionary>()
}

fn field(d: &CFDictionary, name: &str) -> Option<CFType> {
    let name = CFString::new(name);
    let value = d.find(name.as_concrete_TypeRef() as *const c_void)?;
    // SAFETY: словарь из динамического хранилища держит объекты CF; берём свою ссылку
    Some(unsafe { CFType::wrap_under_get_rule(*value) })
}

fn text(d: &CFDictionary, name: &str) -> Option<String> {
    Some(field(d, name)?.downcast::<CFString>()?.to_string())
}

fn strings(d: &CFDictionary, name: &str) -> Vec<String> {
    let Some(array) = field(d, name).and_then(|v| v.downcast::<CFArray>()) else { return vec![] };
    array
        .iter()
        // SAFETY: элементы массива CF — объекты CF
        .filter_map(|item| unsafe { CFType::wrap_under_get_rule(*item) }.downcast::<CFString>())
        .map(|s| s.to_string())
        .collect()
}

fn network(store: &SCDynamicStore) -> (Vec<String>, bool) {
    let primaries: Vec<_> = ["IPv4", "IPv6"]
        .into_iter()
        .filter_map(|family| {
            let d = dictionary(store, &format!("State:/Network/Global/{family}"))?;
            Some((family, text(&d, "PrimaryInterface")?, text(&d, "Router").unwrap_or_default()))
        })
        .collect();
    let mut addresses = vec![];
    for key in store.get_keys(ADDRESS_KEYS).iter().flat_map(|keys| keys.iter()) {
        let key = key.to_string();
        let Some(d) = dictionary(store, &key) else { continue };
        let interface = text(&d, "InterfaceName").unwrap_or_else(|| key.split('/').nth(3).unwrap_or_default().to_string());
        addresses.extend(strings(&d, "Addresses").into_iter().map(|ip| (interface.clone(), ip)));
    }
    logic::snapshot(&primaries, &addresses)
}

fn changed(store: &SCDynamicStore) {
    logic::changed_in(&LAST, || network(store), |up| tell(Signal::Network { up }));
}

fn on_network(store: SCDynamicStore, _keys: CFArray<CFString>, _info: &mut ()) {
    changed(&store);
}

fn watch_network() {
    let store = SCDynamicStoreBuilder::new("airoute.signals")
        .callback_context(SCDynamicStoreCallBackContext { callout: on_network as fn(SCDynamicStore, CFArray<CFString>, &mut ()), info: () })
        .build();
    let keys: CFArray<CFString> = CFArray::from_CFTypes(&[]);
    let patterns = CFArray::from_CFTypes(&[CFString::new(ADDRESS_KEYS), CFString::new(GLOBAL_KEYS)]);
    let (now, up) = network(&store);
    *lock(&LAST) = now;
    if !up {
        tell(Signal::Network { up });
    }
    if !store.set_notification_keys(&keys, &patterns) {
        return;
    }
    let source = store.create_run_loop_source();
    // SAFETY: постоянная CoreFoundation
    CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
    // то, что поменялось между первым слепком и подпиской
    changed(&store);
    CFRunLoop::run_current();
}

type PowerCallback = unsafe extern "C" fn(*mut c_void, u32, u32, *mut c_void);

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IORegisterForSystemPower(refcon: *mut c_void, port: *mut *mut c_void, callback: PowerCallback, notifier: *mut u32) -> u32;
    fn IOAllowPowerChange(root: u32, notification: isize) -> i32;
    fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> CFRunLoopSourceRef;
}

unsafe extern "C" fn on_power(_: *mut c_void, _: u32, message: u32, argument: *mut c_void) {
    let (signal, allow) = logic::power_action(message);
    if let Some(signal) = signal {
        // паника не должна ни пересечь границу C, ни оставить систему без ответа
        let _ = std::panic::catch_unwind(|| tell(signal));
    }
    if allow {
        IOAllowPowerChange(ROOT.load(Ordering::SeqCst), argument as isize);
    }
}

fn watch_power() {
    let mut port = std::ptr::null_mut();
    let mut notifier = 0;
    // SAFETY: обработчик — обычная функция программы, порт и подписка живут до конца процесса
    unsafe {
        let root = IORegisterForSystemPower(std::ptr::null_mut(), &mut port, on_power, &mut notifier);
        if root == 0 {
            return;
        }
        ROOT.store(root, Ordering::SeqCst);
        let source = CFRunLoopSource::wrap_under_get_rule(IONotificationPortGetRunLoopSource(port));
        CFRunLoop::get_current().add_source(&source, kCFRunLoopCommonModes);
    }
    CFRunLoop::run_current();
}

/// Подписывается на извещения; один раз за жизнь программы, отписываться не нужно.
pub fn watch_signals(f: impl Fn(Signal) + Send + Sync + 'static) {
    if HANDLER.set(Box::new(f)).is_err() {
        return;
    }
    // разные потоки: долгий обработчик сети не должен задерживать сон
    std::thread::spawn(watch_network);
    std::thread::spawn(watch_power);
}
