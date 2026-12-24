use super::info::Info;
use leptos::prelude::*;

/// Строка настройки: название, пояснение за «i» и то, чем строка управляет.
#[component]
pub fn Row(
    #[prop(into)] title: Signal<String>,
    /// Пояснение, без которого можно обойтись: видно по наведению.
    #[prop(optional, into)]
    info: Option<Signal<String>>,
    /// То, что надо видеть сразу: одна короткая строка под названием.
    #[prop(optional, into)]
    note: MaybeProp<String>,
    /// Эта строка — предупреждение.
    #[prop(optional)]
    warn: bool,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="set">
            <span class="words">
                {title}
                {move || note.get().map(|note| view! { <small class:warn=warn>{note}</small> })}
            </span>
            {info.map(|text| view! { <Info text=text /> })}
            {children()}
        </div>
    }
}
