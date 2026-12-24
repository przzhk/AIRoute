//! Значок программы на плитке: настоящий из её exe, а если программы на компьютере нет, то встроенный логотип.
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

/// Логотипы, которые уже готовые плитки: белая подложка им не нужна.
fn is_tile(id: &str) -> bool {
    matches!(id, "chatgpt" | "cursor" | "suno")
}

/// Что показать и какой подложкой.
#[derive(Clone, PartialEq)]
struct Art {
    src: Option<String>,
    class: &'static str,
}

fn art(id: &str, icon: Option<String>) -> Art {
    // У ChatGPT значок в exe прозрачный: тёмный узел пропадает на тёмном фоне. Берём встроенную плитку.
    let own = icon.filter(|_| id != "chatgpt");
    let class = match (&own, bundled(id)) {
        (Some(_), _) => "tile own",
        (None, None) => "tile none",
        (None, Some(_)) if is_tile(id) => "tile full",
        (None, Some(_)) => "tile",
    };
    Art { src: own.or_else(|| bundled(id).map(String::from)), class }
}

#[component]
pub fn AppIcon(
    #[prop(into)] id: Signal<String>,
    #[prop(into, optional)] icon: Signal<Option<String>>,
    /// Программа открыта: точка в углу.
    #[prop(into, optional)]
    live: Signal<bool>,
    /// Программа заморожена: снежинка поверх.
    #[prop(into, optional)]
    frozen: Signal<bool>,
) -> impl IntoView {
    let shown = Memo::new(move |_| id.with(|id| art(id, icon.get())));
    let known = Memo::new(move |_| shown.with(|a| a.src.is_some()));
    view! {
        <span class=move || shown.with(|a| a.class) class:frozen=frozen>
            <Show when=move || known.get() fallback=|| view! { <Ico icon=Icon::APPS /> }>
                <img src=move || shown.with(|a| a.src.clone()) alt="" draggable="false" />
            </Show>
            <Show when=move || frozen.get()>
                <Ico icon=Icon::SNOW class="ice" />
            </Show>
            <Show when=move || live.get() && !frozen.get()>
                <span class="live" role="img" title="Открыта" aria-label="Открыта"></span>
            </Show>
        </span>
    }
}
