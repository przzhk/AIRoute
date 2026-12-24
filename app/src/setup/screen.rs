use crate::components::button::Button;
use leptos::children::ViewFn;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

/// Заголовок шага с пояснением, если оно нужно. Фокус переходит на заголовок при смене шага.
pub fn heading(title: impl Into<Signal<&'static str>>, text: impl Into<Signal<&'static str>>) -> impl IntoView {
    let (title, text) = (title.into(), text.into());
    view! {
        <header>
            <h1 tabindex="-1">{title}</h1>
            <Show when=move || !text.get().is_empty()><p>{text}</p></Show>
        </header>
    }
}

/// Один шаг мастера: заголовок, содержимое и ряд кнопок внизу. Enter нажимает главную.
#[component]
pub fn Screen(
    #[prop(into)] hero: ViewFn,
    #[prop(into)] actions: ViewFn,
    #[prop(into)] on_submit: Callback<()>,
    #[prop(optional, into)] back: Option<Callback<()>>,
    /// Что стоит слева внизу, когда возвращаться некуда.
    #[prop(optional, into)]
    start: Option<ViewFn>,
    children: Children,
) -> impl IntoView {
    let submit = move |e: SubmitEvent| {
        e.prevent_default();
        on_submit.run(());
    };
    view! {
        <form on:submit=submit>
            {hero.run()}
            {children()}
            <div class="foot">
                {start.map(|start| start.run())}
                {back.map(|back| view! { <Button on:click=move |_| { back.try_run(()); }>"Назад"</Button> })}
                <span class="grow"></span>
                {actions.run()}
            </div>
        </form>
    }
}
