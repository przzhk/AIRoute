//! Слежка за настройками прокси (WP1): извещения SCDynamicStore.

use system_configuration::core_foundation::array::CFArray;
use system_configuration::core_foundation::propertylist::{create_data, kCFPropertyListXMLFormat_v1_0};
use system_configuration::core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use system_configuration::core_foundation::string::CFString;
use std::sync::atomic::{AtomicBool, Ordering};
use system_configuration::dynamic_store::{SCDynamicStore, SCDynamicStoreBuilder, SCDynamicStoreCallBackContext};

const PATTERNS: [&str; 4] = [
    "State:/Network/Global/Proxies",
    "Setup:/Network/Service/[^/]+/Proxies",
    "Setup:/Network/Service/[^/]+",
    "State:/Network/Global/IPv[46]",
];

struct Watch {
    on_change: Box<dyn Fn() + Send>,
    seen: Vec<u8>,
}

/// Всё, за чем следим, одной строкой байтов (XML списка свойств пишется с упорядоченными ключами).
fn values(store: &SCDynamicStore) -> Vec<u8> {
    let mut keys: Vec<String> = PATTERNS
        .iter()
        .filter_map(|p| store.get_keys(*p))
        .flat_map(|found| found.iter().map(|k| k.to_string()).collect::<Vec<_>>())
        .collect();
    keys.sort();
    let mut all = vec![];
    for key in keys {
        all.extend_from_slice(key.as_bytes());
        if let Some(value) = store.get(key.as_str()) {
            if let Ok(data) = create_data(value.as_CFTypeRef(), kCFPropertyListXMLFormat_v1_0) {
                all.extend_from_slice(data.bytes());
            }
        }
    }
    all
}

fn changed(store: SCDynamicStore, _keys: CFArray<CFString>, watch: &mut Watch) {
    let now = values(&store);
    // переписанное тем же — не перемена: иначе наше же применение зациклило бы поток
    if now == watch.seen {
        return;
    }
    watch.seen = now;
    super::pac::forget_cached();
    (watch.on_change)();
}

/// Зовёт `on_change` из своего потока, когда меняются настройки прокси или сеть. Один раз за жизнь программы.
pub fn watch_proxy_settings(on_change: impl Fn() + Send + 'static) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        // слепок до подписки берёт отдельная сессия: эта уходит в обработчик
        let seen = values(&SCDynamicStoreBuilder::new("airoute.watch.first").build());
        let store = SCDynamicStoreBuilder::new("airoute.watch")
            .callback_context(SCDynamicStoreCallBackContext { callout: changed as fn(SCDynamicStore, CFArray<CFString>, &mut Watch), info: Watch { on_change: Box::new(on_change), seen } })
            .build();
        let keys: CFArray<CFString> = CFArray::from_CFTypes(&[]);
        let patterns = CFArray::from_CFTypes(&PATTERNS.map(CFString::new));
        if !store.set_notification_keys(&keys, &patterns) {
            return;
        }
        let source = store.create_run_loop_source();
        // SAFETY: постоянная CoreFoundation
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
        CFRunLoop::run_current();
    });
}
