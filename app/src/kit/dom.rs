//! Страница целиком: видимость, тема, просьба убрать движение.

use airoute_contract::Theme;
use leptos::ev;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, ResizeObserver};

fn media(query: &str) -> Option<web_sys::MediaQueryList> {
    window().match_media(query).ok().flatten()
}

fn matches(query: &str) -> bool {
    media(query).is_some_and(|m| m.matches())
}

/// Просьба Windows убрать движение: остаются только смена цвета и проявление.
pub fn reduced_motion() -> bool {
    matches("(prefers-reduced-motion: reduce)")
}

pub fn page_hidden() -> bool {
    document().hidden()
}

/// Свойство data-… у корня страницы: по ним живут стили.
pub fn mark_root(name: &str, value: &str) {
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute(&format!("data-{name}"), value);
    }
}

/// Пока окно скрыто, движения стоят: стили видят data-hidden и останавливают все анимации.
pub fn watch_visibility() {
    let mark = || {
        if let Some(root) = document().document_element() {
            let _ = root.toggle_attribute_with_force("data-hidden", page_hidden());
        }
    };
    window_event_listener(ev::visibilitychange, move |_| mark());
    mark();
}

/// Тема: системная, светлая или тёмная.
pub fn follow_theme(theme: Memo<Theme>) {
    const DARK: &str = "(prefers-color-scheme: dark)";
    let system_dark = RwSignal::new(matches(DARK));
    if let Some(query) = media(DARK) {
        let changed = Closure::<dyn Fn()>::new(move || system_dark.set(matches(DARK)));
        let _ = query.add_event_listener_with_callback("change", changed.as_ref().unchecked_ref());
        // слушают один объект запроса: его и обработчик держим до конца жизни окна
        changed.forget();
        std::mem::forget(query);
    }
    Effect::new(move |_| {
        let dark = match theme.get() {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => system_dark.get(),
        };
        mark_root("theme", if dark { "dark" } else { "light" });
    });
}

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

/// Что окно запомнило между запусками.
pub fn remembered(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

pub fn remember(key: &str, value: &str) {
    if let Some(storage) = storage() {
        let _: Result<(), JsValue> = storage.set_item(key, value);
    }
}

/// Звать changed при каждом изменении размера узла (и сразу после подписки). Подписка живёт, пока жив вызывающий:
/// внутри эффекта — до его следующего запуска.
pub fn watch_size(el: &Element, changed: impl FnMut() + 'static) {
    let callback = Closure::<dyn FnMut()>::new(changed);
    let Ok(observer) = ResizeObserver::new(callback.as_ref().unchecked_ref()) else { return };
    observer.observe(el);
    let held = StoredValue::new_local(Some((observer, callback)));
    on_cleanup(move || {
        if let Some((observer, _)) = held.try_update_value(Option::take).flatten() {
            observer.disconnect();
        }
    });
}
