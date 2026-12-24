use leptos::children::ViewFn;
use leptos::prelude::*;

/// Часть раскрытой строки: название, действие справа и пояснение под ним.
#[component]
pub fn Part(#[prop(into)] title: Signal<String>, #[prop(optional, into)] action: Option<ViewFn>, #[prop(optional)] children: Option<Children>) -> impl IntoView {
    view! {
        <div class="part">
            <div class="line"><strong>{title}</strong>{action.map(|action| action.run())}</div>
            {children.map(|children| children())}
        </div>
    }
}
