use leptos::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Variant {
    #[default]
    Default,
    /// Главное действие (лайм).
    Primary,
    Danger,
    /// Без подложки.
    Ghost,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

fn classes(variant: Variant, size: Size, extra: &str) -> String {
    let variant = match variant {
        Variant::Default => "",
        Variant::Primary => "primary",
        Variant::Danger => "danger",
        Variant::Ghost => "ghost",
    };
    let size = match size {
        Size::Small => "s",
        Size::Medium => "",
        Size::Large => "big",
    };
    ["btn", variant, size, extra].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Кнопка. Остальные свойства и обработчики ставит вызывающий: `<Button on:click=…  attr:title=…>`.
#[component]
pub fn Button(
    #[prop(optional, into)] variant: Signal<Variant>,
    #[prop(optional)] size: Size,
    /// Идёт работа: вместо надписи крутится кольцо, ширина не меняется, повторно нажать нельзя.
    #[prop(optional, into)] busy: Signal<bool>,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional)] class: &'static str,
    /// submit у кнопки формы.
    #[prop(default = "button")] kind: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <button type=kind class=move || classes(variant.get(), size, class) disabled=move || disabled.get() || busy.get()
            aria-busy=move || busy.get().then_some("true")>
            <span class="btn-label">{children()}</span>
            {move || busy.get().then(|| view! { <span class="spin" aria-hidden="true"></span> })}
        </button>
    }
}
