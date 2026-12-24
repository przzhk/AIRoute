use super::ico::{Ico, Icon};
use crate::kit::disclosure::use_disclosure;
use leptos::children::ViewFn;
use leptos::prelude::*;
use std::cell::Cell;

/// Что показать в строке: надпись или кусок разметки. Замыкание перечитывается, когда меняется то, что оно читает.
#[derive(Clone)]
pub struct Content {
    shown: Signal<bool>,
    view: ViewFn,
}

impl Content {
    /// Только пока shown: в остальное время места в разметке не занимает.
    pub fn when(shown: impl Fn() -> bool + Send + Sync + 'static, content: impl Into<Content>) -> Content {
        let shown = Memo::new(move |_| shown());
        Content { shown: shown.into(), ..content.into() }
    }

    fn view(self) -> impl IntoView {
        let view = self.view;
        move || view.run()
    }

    fn inside(self, class: &'static str) -> impl IntoView {
        move || self.shown.get().then(|| view! { <span class=class>{self.clone().view()}</span> })
    }
}

impl<F, V> From<F> for Content
where
    F: Fn() -> V + Send + Sync + 'static,
    V: IntoView + 'static,
{
    fn from(view: F) -> Self {
        Content { shown: Signal::stored(true), view: view.into() }
    }
}

impl From<&'static str> for Content {
    fn from(text: &'static str) -> Self {
        Content::from(move || text)
    }
}

impl From<String> for Content {
    fn from(text: String) -> Self {
        Content::from(move || text.clone())
    }
}

/// Название и пояснение строки.
fn words(title: Content, desc: Option<Content>) -> impl IntoView {
    (title.inside("t"), desc.map(|desc| desc.inside("d")))
}

/// id, не повторяющийся в окне.
fn next_id() -> String {
    thread_local!(static LAST: Cell<u32> = const { Cell::new(0) });
    format!("disc-{}", LAST.with(|last| last.replace(last.get() + 1)))
}

/// Строка панели: значок, название с пояснением и то, чем строка управляет.
#[component]
pub fn Row(
    #[prop(into)] title: Content,
    #[prop(optional, into)] desc: Option<Content>,
    /// Значок слева.
    #[prop(optional, into)]
    lead: Option<Content>,
    #[prop(optional)] class: &'static str,
    /// Если задано, строка раскрывается по нажатию и показывает это под собой.
    #[prop(optional, into)]
    details: Option<ViewFn>,
    #[prop(optional)] default_open: bool,
    /// То, чем строка управляет: переключатель, кнопка. Нажатие по нему строку не раскрывает.
    #[prop(optional)]
    children: Option<Children>,
) -> impl IntoView {
    let lead = lead.map(Content::view);
    let control = children.map(|children| children());
    let Some(details) = details else {
        let classes = if class.is_empty() { "row".to_string() } else { format!("row {class}") };
        return view! {
            <div class=classes>
                {lead}
                <div class="grow">{words(title, desc)}</div>
                {control}
            </div>
        }
        .into_any();
    };

    let open = RwSignal::new(default_open);
    let id = next_id();
    let disclosure = use_disclosure(open.into());
    let (node, mounted) = (disclosure.node, disclosure.mounted);
    let body_id = id.clone();
    let classes =
        move || ["disc", if open.get() { "open" } else { "" }, class].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" ");
    view! {
        <div class=classes>
            <div class="row disc-head">
                {lead}
                // вся строка нажимается: кнопка растянута на неё псевдоэлементом, управление лежит выше
                <button type="button" class="grow disc-btn" aria-expanded=move || open.get().to_string()
                    aria-controls=move || mounted.get().then(|| id.clone()) on:click=move |_| open.update(|o| *o = !*o)>
                    {words(title, desc)}
                </button>
                {control}
                <Ico icon=Icon::DOWN class="disc-mark" />
            </div>
            <Show when=move || mounted.get()>
                // содержимое строится один раз на раскрытие; меняющееся внутри себя следит за собой само
                <div class="disc-body" id=body_id.clone() node_ref=node>{untrack(|| details.run())}</div>
            </Show>
        </div>
    }
    .into_any()
}
