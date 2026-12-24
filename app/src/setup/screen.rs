use leptos::children::ViewFn;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

/// Заголовок шага с пояснением. Фокус переходит на заголовок при смене шага.
pub fn heading(title: impl Into<Signal<&'static str>>, text: impl Into<Signal<&'static str>>) -> impl IntoView {
    let (title, text) = (title.into(), text.into());
    view! {
        <header>
            <h1 tabindex="-1">{title}</h1>
            <p class="lead">{text}</p>
        </header>
    }
}

/// Один шаг мастера: шапка, содержимое и ряд кнопок внизу. Enter нажимает главную.
#[component]
pub fn Screen(
    /// Заголовок с пояснением (`heading`) или поле со схемой на последнем шаге.
    #[prop(into)]
    hero: ViewFn,
    #[prop(into)] actions: ViewFn,
    #[prop(into)] on_submit: Callback<()>,
    #[prop(optional, into)] back: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    let submit = move |e: SubmitEvent| {
        e.prevent_default();
        on_submit.run(());
    };
    view! {
        <form class="setup-screen" on:submit=submit>
            <div class="setup-body">
                {hero.run()}
                {children()}
            </div>
            <div class="setup-actions">
                {back.map(|back| view! {
                    <button type="button" class="btn ghost back" on:click=move |_| { back.try_run(()); }>"Назад"</button>
                })}
                {actions.run()}
            </div>
        </form>
    }
}
