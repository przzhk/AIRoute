use leptos::prelude::*;

/// Ход установки и загрузки: линия того же рисунка, что и на схеме. Наполняется обрезкой, без смены размеров.
#[component]
pub fn ProgressLine(
    /// 0–100; None, пока сколько осталось неизвестно.
    #[prop(into)]
    percent: Signal<Option<u8>>,
    /// Что идёт, для чтения с экрана. Видимую подпись ставит тот, кто показывает ход.
    #[prop(into)]
    label: Signal<String>,
) -> impl IntoView {
    let p = move || percent.get().map(|p| p.min(100));
    view! {
        <div class=move || if p().is_none() { "progress wait" } else { "progress" } role="progressbar" aria-label=label
            aria-valuemin="0" aria-valuemax="100" aria-valuenow=move || p().map(|p| p.to_string())>
            <i style:clip-path=move || p().map(|p| format!("inset(0 {}% 0 0 round 4px)", 100 - p))></i>
        </div>
    }
}
