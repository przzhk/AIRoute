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
pub fn Flag(#[prop(into)] code: Signal<String>, #[prop(into)] size: Signal<f64>) -> impl IntoView {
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
    let px = move || format!("{}px", size.get());
    let known = Memo::new(move |_| shown.with(|c| !c.is_empty()));
    view! {
        <Show when=move || known.get() fallback=move || view! { <span class="flag none" style:width=px style:height=px><Ico icon=Icon::PROXY /></span> }>
            <span class="flag" style:width=px style:height=px>
                // у рисунка только пропорции: без своих размеров он не заполняет кружок.
                // Имя берётся из подсказки: alt вместе с ней читался бы дважды
                <img src=move || file(&shown.get()) title=move || country_name(&shown.get()) draggable="false"
                    style:position="absolute" style:height="100%" style:left="50%" style:transform="translateX(-50%)" />
            </span>
        </Show>
    }
}
