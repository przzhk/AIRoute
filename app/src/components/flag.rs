//! Флаг страны выхода. Рисунки лежат рядом с окном файлами (country-flag-icons, MIT): в код они не попадают.

use super::ico::{Ico, Icon};
use crate::kit::format::country_name;
use leptos::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::HtmlImageElement;

fn file(code: &str) -> String {
    format!("flags/{}.svg", code.to_uppercase())
}

/// Дождаться рисунка, чтобы флаг стоял на месте с первого кадра. false — такого флага нет, вместо него глобус.
pub async fn load(code: &str) -> bool {
    if code.is_empty() {
        return false;
    }
    let Ok(image) = HtmlImageElement::new() else { return false };
    image.set_src(&file(code));
    JsFuture::from(image.decode()).await.is_ok()
}

#[component]
pub fn Flag(
    #[prop(into)] code: Signal<String>,
    /// Сторона, px; без неё размер задают стили.
    #[prop(optional)]
    size: Option<u32>,
) -> impl IntoView {
    // показанный флаг меняется, когда новый уже нарисован: пустого кружка между странами нет
    let shown = RwSignal::new(code.get_untracked());
    Effect::new(move |_| {
        let next = code.get();
        leptos::task::spawn_local_scoped(async move {
            let ready = load(&next).await;
            if code.try_get_untracked().as_ref() != Some(&next) {
                return;
            }
            shown.set(if ready { next } else { String::new() });
        });
    });
    let px = size.map(|size| format!("{size}px"));
    let known = Memo::new(move |_| shown.with(|c| !c.is_empty()));
    view! {
        <span class="flag" class:none=move || !known.get() style:width=px.clone() style:height=px>
            <Show when=move || known.get() fallback=|| view! { <Ico icon=Icon::GLOBE /> }>
                // имя берётся из подсказки: alt вместе с ней читался бы дважды
                <img src=move || file(&shown.get()) title=move || country_name(&shown.get()) draggable="false" />
            </Show>
        </span>
    }
}
