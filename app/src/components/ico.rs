//! Значки: линии в поле 24×24, цвет и толщину задают стили.

use leptos::prelude::*;

/// Содержимое <svg> значка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon(&'static str);

impl Icon {
    pub const MINI: Icon = Icon(r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M13 12h5v4h-5z"/>"#);
    pub const MINUS: Icon = Icon(r#"<path d="M6 12h12"/>"#);
    pub const SQUARE: Icon = Icon(r#"<rect x="6" y="6" width="12" height="12" rx="2"/>"#);
    pub const X: Icon = Icon(r#"<path d="M6 6l12 12M18 6 6 18"/>"#);
    pub const COMPUTER: Icon = Icon(r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M9 20h6M12 16v4"/>"#);
    pub const POWER: Icon = Icon(r#"<path d="M12 3v8M6.6 6.6a7.6 7.6 0 1 0 10.8 0"/>"#);
    pub const WAIT: Icon = Icon(r#"<path d="M12 3.5a8.5 8.5 0 1 1-8.5 8.5"/>"#);
    pub const NO_NET: Icon = Icon(
        r#"<path d="M4 4l16 16M5 12.5a10 10 0 0 1 4-2.3M19 12.5a10 10 0 0 0-5-2.6M8.5 16a5 5 0 0 1 6 0M12 19.5h.01M2.5 9A14 14 0 0 1 6 6.7M21.5 9A14 14 0 0 0 11 5.6"/>"#,
    );
    pub const SNOW: Icon = Icon(r#"<path d="M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9M9.5 4.5 12 7l2.5-2.5M9.5 19.5 12 17l2.5 2.5"/>"#);
    pub const GLOBE: Icon =
        Icon(r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5c-2.4-2.3-3.6-5.1-3.6-8.5S9.6 5.8 12 3.5z"/>"#);
    pub const APPS: Icon = Icon(
        r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>"#,
    );
    pub const GAUGE: Icon = Icon(r#"<path d="M4.5 18a9 9 0 1 1 15 0M12 14l4-5"/><circle cx="12" cy="14" r="1.2"/>"#);
    pub const REFRESH: Icon = Icon(r#"<path d="M20 11a8 8 0 0 0-14.3-4L4 9M4 4v5h5M4 13a8 8 0 0 0 14.3 4L20 15M20 20v-5h-5"/>"#);
    pub const SWAP: Icon = Icon(r#"<path d="M7 4 3.5 7.5 7 11M4 7.5h16M17 13l3.5 3.5L17 20M20 16.5H4"/>"#);
    pub const DOWN: Icon = Icon(r#"<path d="m7 10 5 5 5-5"/>"#);
    pub const UP: Icon = Icon(r#"<path d="m7 14 5-5 5 5"/>"#);
    pub const ARROW_UP: Icon = Icon(r#"<path d="M12 19V5M6 11l6-6 6 6"/>"#);
    pub const ARROW_DOWN: Icon = Icon(r#"<path d="M12 5v14M6 13l6 6 6-6"/>"#);
    pub const PLUS: Icon = Icon(r#"<path d="M12 5v14M5 12h14"/>"#);
    pub const DOTS: Icon = Icon(
        r#"<circle cx="5.5" cy="12" r="1.1" fill="currentColor"/><circle cx="12" cy="12" r="1.1" fill="currentColor"/><circle cx="18.5" cy="12" r="1.1" fill="currentColor"/>"#,
    );
    pub const INFO: Icon = Icon(r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 11v5M12 8h.01"/>"#);
    pub const PEN: Icon = Icon(r#"<path d="M4 20l1-4L16 5l3 3L8 19zM13.5 7.5l3 3"/>"#);
    pub const TRASH: Icon = Icon(r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/>"#);
    pub const SEARCH: Icon = Icon(r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4 4"/>"#);
    pub const LIST: Icon = Icon(r#"<path d="M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01"/>"#);
    pub const COPY: Icon = Icon(r#"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>"#);
    pub const OPEN: Icon = Icon(r#"<path d="M14 4h6v6M20 4l-7 7M10 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4"/>"#);
    pub const ALERT: Icon = Icon(r#"<path d="M12 4 2.8 19.5h18.4zM12 10v4M12 17h.01"/>"#);
    pub const EYE: Icon =
        Icon(r#"<path d="M2.8 12S6.2 5.8 12 5.8 21.2 12 21.2 12 17.8 18.2 12 18.2 2.8 12 2.8 12z"/><circle cx="12" cy="12" r="2.8"/>"#);
    pub const EYE_OFF: Icon = Icon(
        r#"<path d="M4 4l16 16M9.9 6.1c.7-.2 1.4-.3 2.1-.3 5.8 0 9.2 6.2 9.2 6.2a17 17 0 0 1-2.6 3.3M6.4 7.6A16 16 0 0 0 2.8 12s3.4 6.2 9.2 6.2c1.5 0 2.8-.4 4-1M9.9 10a2.9 2.9 0 0 0 4 4"/>"#,
    );
    pub const SERVER: Icon = Icon(
        r#"<rect x="4" y="4" width="16" height="7" rx="2"/><rect x="4" y="13" width="16" height="7" rx="2"/><path d="M8 7.5h.01M8 16.5h.01"/>"#,
    );
    pub const CHECK: Icon = Icon(r#"<path d="m5 12.5 4.5 4.5L19 7.5"/>"#);
}

#[component]
pub fn Ico(#[prop(into)] icon: Signal<Icon>, #[prop(optional)] class: &'static str) -> impl IntoView {
    view! { <svg viewBox="0 0 24 24" class=format!("ico {class}") aria-hidden="true" inner_html=move || icon.get().0></svg> }
}
