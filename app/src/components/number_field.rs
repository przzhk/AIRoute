use crate::kit::number::parse_bounded;
use leptos::prelude::*;

/// Поле целого числа в границах.
#[component]
pub fn NumberField(
    /// None — своё значение ещё не задано.
    #[prop(into)]
    value: Signal<Option<u32>>,
    min: u32,
    max: u32,
    /// Вызывается по Enter, стрелкам и уходу из поля, только с числом в границах.
    #[prop(into)]
    on_commit: Callback<u32>,
    label: &'static str,
    #[prop(optional)] suffix: Option<&'static str>,
    #[prop(optional)] placeholder: Option<&'static str>,
    /// Что сказать, если набрано не то. С этой подписью неверное не сохраняется, а остаётся в поле.
    #[prop(optional)]
    invalid_text: Option<&'static str>,
) -> impl IntoView {
    // пока человек печатает, поле живёт своим текстом; None — показывает значение из программы
    let draft = RwSignal::new(None::<String>);
    let text = move || draft.get().unwrap_or_else(|| value.get().map_or_else(String::new, |v| v.to_string()));
    let wrong = Memo::new(move |_| {
        draft.with(|d| d.as_deref().is_some_and(|d| !d.trim().is_empty() && !parse_bounded(d, min, max).is_some_and(|p| p.in_range)))
    });
    let parsed = move || {
        let shown = draft.get_untracked().or_else(|| value.get_untracked().map(|v| v.to_string()));
        shown.and_then(|t| parse_bounded(&t, min, max)).map(|p| p.value)
    };
    let commit = move |given: Option<u32>| {
        if given.is_none() && invalid_text.is_some() && wrong.get_untracked() {
            return;
        }
        let next = given.or_else(parsed);
        draft.set(None);
        if let Some(next) = next.filter(|next| Some(*next) != value.get_untracked()) {
            on_commit.run(next);
        }
    };

    view! {
        <label class="num">
            <input class="num-in" inputmode="numeric" autocomplete="off" aria-label=label aria-invalid=move || wrong.get().then_some("true")
                title=format!("От {min} до {max}") placeholder=placeholder size=max.to_string().len().to_string() prop:value=text
                on:input=move |e| draft.set(Some(event_target_value(&e)))
                // blur приходит и полю, которое убирают вместе со страницей: сигналов тогда уже нет
                on:blur=move |_| if draft.try_get_untracked().flatten().is_some() { commit(None) }
                on:keydown=move |e| match e.key().as_str() {
                    "Enter" => commit(None),
                    "Escape" if draft.get_untracked().is_some() => {
                        e.prevent_default();
                        draft.set(None);
                    }
                    key @ ("ArrowUp" | "ArrowDown") => {
                        e.prevent_default();
                        let step = if key == "ArrowUp" { 1 } else { -1 };
                        let next = parsed().map_or(i64::from(min) - step, i64::from) + step;
                        commit(Some(next.clamp(min.into(), max.into()) as u32));
                    }
                    _ => {}
                } />
            {suffix.map(|suffix| view! { <span>{suffix}</span> })}
        </label>
        {move || invalid_text.filter(|_| wrong.get()).map(|text| view! { <span class="num-err" role="alert">{text}</span> })}
    }
}
