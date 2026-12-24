use leptos::children::ViewFn;
use leptos::prelude::*;
use std::cell::Cell;

/// id заголовка, не повторяющийся в окне.
fn next_id() -> String {
    thread_local!(static LAST: Cell<u32> = const { Cell::new(0) });
    format!("block-{}", LAST.with(|last| last.replace(last.get() + 1)))
}

/// Часть раскрытой строки: название, действие справа и пояснение под ним.
#[component]
pub fn Block(
    #[prop(into)] title: String,
    #[prop(optional, into)] action: Option<ViewFn>,
    children: Children,
) -> impl IntoView {
    let id = next_id();
    let labelled_by = id.clone();
    view! {
        <section class="block" aria-labelledby=labelled_by>
            <div class="block-head"><h3 id=id>{title}</h3>{action.map(|action| action.run())}</div>
            {children()}
        </section>
    }
}
