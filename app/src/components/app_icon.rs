//! Значок программы: настоящий из её exe, а если программы на компьютере нет, то встроенный логотип.
//! Картинки лежат рядом с окном файлами.

use super::ico::{Ico, Icon};
use leptos::prelude::*;

/// Встроенные логотипы: для программ, которых нет на компьютере, и для наборов адресов. Ключ cursor — это Grok Build.
fn bundled(id: &str) -> Option<&'static str> {
    Some(match id {
        "claude" => "apps/claude.svg",
        "chatgpt" => "apps/chatgpt.png",
        "antigravity" => "apps/antigravity.svg",
        "cursor" => "apps/grok-build.png",
        "perplexity" => "apps/perplexity.svg",
        "midjourney" => "apps/midjourney.svg",
        "grok" => "apps/grok.svg",
        "mistral" => "apps/mistral.svg",
        "copilot" => "apps/github-copilot.svg",
        "elevenlabs" => "apps/elevenlabs.svg",
        "suno" => "apps/suno.png",
        "spotify" => "apps/spotify.svg",
        "notion" => "apps/notion.svg",
        _ => return None,
    })
}

/// Значки, которые уже готовые плитки или круги: белая подложка им не нужна.
fn shape(id: &str) -> Option<&'static str> {
    match id {
        "chatgpt" | "cursor" => Some("tile"),
        "suno" => Some("disc"),
        _ => None,
    }
}

/// Что показать и какой подложкой.
#[derive(Clone, PartialEq)]
struct Art {
    src: Option<String>,
    class: String,
}

fn art(id: &str, icon: Option<String>) -> Art {
    // У ChatGPT значок в exe прозрачный: тёмный узел пропадает на тёмном фоне. Берём встроенную плитку.
    let own = icon.filter(|_| id != "chatgpt");
    let shape = match &own {
        Some(_) => None,
        None => Some(shape(id).unwrap_or(if bundled(id).is_some() { "plate" } else { "none" })),
    };
    Art {
        src: own.or_else(|| bundled(id).map(String::from)),
        class: shape.map_or_else(|| "app-ico".into(), |shape| format!("app-ico {shape}")),
    }
}

#[component]
pub fn AppIcon(#[prop(into)] id: Signal<String>, #[prop(into, optional)] icon: Signal<Option<String>>, #[prop(into)] size: Signal<f64>) -> impl IntoView {
    let shown = Memo::new(move |_| id.with(|id| art(id, icon.get())));
    let known = Memo::new(move |_| shown.with(|a| a.src.is_some()));
    let px = move || format!("{}px", size.get());
    view! {
        <span class=move || shown.with(|a| a.class.clone()) style:width=px style:height=px>
            <Show when=move || known.get() fallback=|| view! { <Ico icon=Icon::APPS /> }>
                <img src=move || shown.with(|a| a.src.clone()) alt="" draggable="false" />
            </Show>
        </span>
    }
}
