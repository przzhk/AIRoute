use crate::kit::format::format_uptime;
use crate::store::Store;
use leptos::prelude::*;

/// Тикает сама: раз в секунду перерисовывается только эта строка.
#[component]
pub fn Uptime(
    /// С какого момента, мс с 1970.
    #[prop(into)]
    since: Signal<i64>,
) -> impl IntoView {
    let text = Store::get().clock.read(move || format_uptime(((js_sys::Date::now() as i64 - since.get()) / 1000).max(0)));
    view! { <span class="uptime">"Работает " {text}</span> }
}
