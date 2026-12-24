//! Значки: линии в поле 24×24, цвет и толщину задают стили.

use leptos::prelude::*;

/// Содержимое <svg> значка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon(&'static str);

impl Icon {
    pub const HOME: Icon = Icon(r#"<path d="M4 11 12 4l8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z"/>"#);
    pub const SERVERS: Icon = Icon(r#"<rect x="4" y="4" width="16" height="7" rx="2"/><rect x="4" y="13" width="16" height="7" rx="2"/><path d="M8 7.5h.01M8 16.5h.01"/>"#);
    pub const PROXY: Icon = Icon(r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5c-2.4-2.3-3.6-5.1-3.6-8.5S9.6 5.8 12 3.5z"/>"#);
    pub const APPS: Icon = Icon(r#"<rect x="4" y="4" width="7" height="7" rx="2"/><rect x="13" y="4" width="7" height="7" rx="2"/><rect x="4" y="13" width="7" height="7" rx="2"/><rect x="13" y="13" width="7" height="7" rx="2"/>"#);
    pub const SETTINGS: Icon = Icon(r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>"#);
    pub const PANEL_OPEN: Icon = Icon(r#"<rect x="4" y="5" width="16" height="14" rx="3"/><path d="M9.5 5v14M13 10l2 2-2 2"/>"#);
    pub const PANEL_CLOSE: Icon = Icon(r#"<rect x="4" y="5" width="16" height="14" rx="3"/><path d="M9.5 5v14M15.5 10l-2 2 2 2"/>"#);
    pub const COMPUTER: Icon = Icon(r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#);
    pub const SNOW: Icon = Icon(r#"<path d="M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9"/>"#);
    pub const GAUGE: Icon = Icon(r#"<path d="M4.5 16a8 8 0 1 1 15 0"/><path d="m12 13 3.5-4"/>"#);
    pub const REFRESH: Icon = Icon(r#"<path d="M20 11a8 8 0 0 0-14.7-4.3M4 5v4h4M4 13a8 8 0 0 0 14.7 4.3M20 19v-4h-4"/>"#);
    pub const UP: Icon = Icon(r#"<path d="m6 15 6-6 6 6"/>"#);
    pub const DOWN: Icon = Icon(r#"<path d="m6 9 6 6 6-6"/>"#);
    pub const X: Icon = Icon(r#"<path d="m6 6 12 12M18 6 6 18"/>"#);
    pub const PLUS: Icon = Icon(r#"<path d="M12 5v14M5 12h14"/>"#);
    pub const SEARCH: Icon = Icon(r#"<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.4-4.4"/>"#);
    pub const PEN: Icon = Icon(r#"<path d="M14.5 4.5 19.5 9.5 9 20H4v-5z"/><path d="m12 7 5 5"/>"#);
    pub const ALERT: Icon = Icon(r#"<path d="M12 4 21 19.5H3z"/><path d="M12 10v4M12 16.8h.01"/>"#);
    pub const CHECK: Icon = Icon(r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#);
}

#[component]
pub fn Ico(#[prop(into)] icon: Signal<Icon>, #[prop(optional)] class: &'static str) -> impl IntoView {
    view! { <svg viewBox="0 0 24 24" class=format!("ico {class}") aria-hidden="true" inner_html=move || icon.get().0></svg> }
}
