use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use web_sys::{Element, HtmlElement, ResizeObserver};

/// Звать changed при каждом изменении размера узла (и сразу после подписки). Подписка живёт, пока жив вызывающий:
/// внутри эффекта — до его следующего запуска.
pub(crate) fn watch_size(el: &Element, changed: impl FnMut() + 'static) {
    let callback = Closure::<dyn FnMut()>::new(changed);
    let Ok(observer) = ResizeObserver::new(callback.as_ref().unchecked_ref()) else { return };
    observer.observe(el);
    let held = StoredValue::new_local(Some((observer, callback)));
    on_cleanup(move || {
        if let Some((observer, _)) = held.try_update_value(Option::take).flatten() {
            observer.disconnect();
        }
    });
}

/// Обрезка, оставляющая от копии ряда только кнопку с номером index.
fn clip_to(root: &HtmlElement, index: Option<usize>) -> String {
    let button = index
        .and_then(|i| root.query_selector(&format!("button:nth-of-type({})", i + 1)).ok().flatten())
        .and_then(|b| b.dyn_into::<HtmlElement>().ok());
    let Some(b) = button else { return "inset(0 100% 0 0)".into() };
    let right = root.client_width() - b.offset_left() - b.offset_width();
    let bottom = root.client_height() - b.offset_top() - b.offset_height();
    format!("inset({}px {right}px {bottom}px {}px round 7px)", b.offset_top(), b.offset_left())
}

/// Выбор одного из нескольких значений. Отметка выбранного — копия всего ряда в цвете выбора,
/// обрезанная по выбранной кнопке: при переходе подписи перекрашиваются ровно по краю отметки.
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
    let node = NodeRef::<Div>::new();
    let clip = RwSignal::new(None::<String>);
    let values: Vec<T> = options.iter().map(|(v, _)| v.clone()).collect();
    let index = Memo::new(move |_| value.with(|now| values.iter().position(|v| v == now)));

    Effect::new(move |_| {
        let index = index.get();
        let Some(root) = node.get() else { return };
        let measured = root.clone();
        let measure = move || {
            let next = Some(clip_to(&measured, index));
            if clip.try_with_untracked(|now| now != &next) == Some(true) {
                clip.set(next);
            }
        };
        measure();
        // ширина меняется, когда приезжает шрифт или сужается окно
        watch_size(&root, measure);
    });

    let measured = Memo::new(move |_| clip.with(Option::is_some));
    let copies: Vec<&'static str> = options.iter().map(|(_, text)| *text).collect();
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

    view! {
        <div class="seg" role="group" aria-label=label node_ref=node>
            {buttons}
            <Show when=move || measured.get()>
                <div class="seg-on" aria-hidden="true" style:clip-path=move || clip.get()>
                    {copies.iter().map(|text| view! { <span>{*text}</span> }).collect_view()}
                </div>
            </Show>
        </div>
    }
}
