use leptos::prelude::*;

/// Выбор одного из нескольких значений.
#[component]
pub fn Seg<T>(
    #[prop(into)] value: Signal<T>,
    /// Значение и подпись.
    #[prop(into)]
    options: Vec<(T, &'static str)>,
    #[prop(into)] on_change: Callback<T>,
    #[prop(into)] label: Signal<String>,
) -> impl IntoView
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let buttons = options
        .into_iter()
        .map(|(option, text)| {
            let chosen = {
                let option = option.clone();
                Memo::new(move |_| value.with(|now| *now == option))
            };
            view! {
                <button type="button" aria-pressed=move || chosen.get().to_string()
                    on:click=move |_| if !chosen.get_untracked() { on_change.run(option.clone()) }>{text}</button>
            }
        })
        .collect_view();
    view! { <div class="tabs" role="group" aria-label=label>{buttons}</div> }
}
