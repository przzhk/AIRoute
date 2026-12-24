use leptos::prelude::*;

/// Панель. Остальные свойства ставит вызывающий: `<Panel attr:aria-label=…>`.
#[component]
pub fn Panel(
    /// Внутренние поля: для текста и форм. Строкам (Row) они не нужны.
    #[prop(optional)]
    pad: bool,
    #[prop(optional)] class: &'static str,
    children: Children,
) -> impl IntoView {
    let classes = ["panel", if pad { "pad" } else { "" }, class].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" ");
    view! { <section class=classes>{children()}</section> }
}
