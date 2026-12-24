use crate::kit::warmup::Warmup;
use leptos::ev;
use leptos::html::{Div, Span};
use leptos::mount::mount_to;
use leptos::prelude::*;
use std::cell::RefCell;
use std::time::Duration;
use wasm_bindgen::prelude::*;
use web_sys::{DomRect, Element};

thread_local! {
    static WARM: RefCell<Warmup> = const { RefCell::new(Warmup::new(400, 300)) };
}

/// Миллисекунды с открытия страницы.
fn now() -> f64 {
    window().performance().map_or(0.0, |p| p.now())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Top,
    Bottom,
}

/// У какого элемента показана и без ли движения.
#[derive(Clone)]
struct Shown {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    instant: bool,
}

impl Shown {
    fn new(rect: DomRect, instant: bool) -> Shown {
        Shown { left: rect.left(), right: rect.right(), top: rect.top(), bottom: rect.bottom(), instant }
    }

    /// Ставится по элементу и не выходит за край окна.
    fn place(&self, tip: &web_sys::HtmlElement, side: Side) {
        let (width, height) = (f64::from(tip.offset_width()), f64::from(tip.offset_height()));
        const GAP: f64 = 8.0;
        let below = self.bottom + GAP;
        let y = match side {
            // над элементом места нет: встаёт под ним
            Side::Top if self.top - GAP - height < 6.0 => below,
            Side::Top => self.top - GAP - height,
            Side::Bottom => below,
        };
        let x = (self.left + self.right - width) / 2.0;
        let limit = |size: Result<JsValue, JsValue>| size.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let fit = |at: f64, max: f64| format!("{}px", at.min(max - 6.0).max(6.0).round());
        let _ = tip.style().set_property("left", &fit(x, limit(window().inner_width()) - width));
        let _ = tip.style().set_property("top", &fit(y, limit(window().inner_height()) - height));
    }
}

/// Сама подсказка: живёт прямо в body. Поповер кладёт её в верхний слой, поэтому видна и над открытым листом.
fn mount_tip(shown: RwSignal<Option<Shown>>, side: Side, label: Signal<String>, hint: Option<String>) -> impl Sized {
    let body = document().body().expect("подсказку показывают на странице");
    mount_to(body, move || {
        let node = NodeRef::<Div>::new();
        Effect::new(move |_| {
            label.track();
            if let (Some(tip), Some(at)) = (node.get(), shown.get()) {
                let _ = tip.show_popover();
                at.place(&tip, side);
            }
        });
        view! {
            <div node_ref=node role="tooltip" popover="manual" class="tip" data-instant=move || shown.with(|s| s.as_ref().is_some_and(|s| s.instant)).then_some("true")>
                {label}
                {hint.map(|hint| view! { <kbd>{hint}</kbd> })}
            </div>
        }
    })
}

/// Подсказка у элемента: первая с задержкой, соседние сразу. Обёртка не меняет раскладку (display: contents).
/// Доступное имя кнопке даёт она сама (aria-label или текст): подсказка только для глаз.
#[component]
pub fn Tooltip(
    #[prop(into)] label: Signal<String>,
    /// Приглушённое продолжение: сочетание клавиш.
    #[prop(optional, into)]
    hint: Option<String>,
    #[prop(optional)] side: Side,
    #[prop(optional, into)] disabled: Signal<bool>,
    /// Без задержки, и нажатие её не прячет: для значка «i», который ради неё и стоит.
    #[prop(optional)]
    at_once: bool,
    children: Children,
) -> impl IntoView {
    let anchor = NodeRef::<Span>::new();
    let shown = RwSignal::new(None::<Shown>);
    let timer = StoredValue::new(None::<TimeoutHandle>);
    let stop = move || {
        if let Some(timer) = timer.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    };
    let hide = move || {
        stop();
        if shown.try_with_untracked(Option::is_some) == Some(true) {
            shown.set(None);
        }
    };
    let show = move |target: Option<Element>, now_please: bool| {
        stop();
        let Some(target) = target.filter(|_| !disabled.get_untracked()) else { return };
        let delay = if now_please { 0 } else { WARM.with_borrow(|warm| warm.delay(now())) };
        let open = move || {
            shown.try_set(Some(Shown::new(target.get_bounding_client_rect(), delay == 0)));
        };
        if delay == 0 {
            open();
        } else {
            timer.set_value(set_timeout_with_handle(open, Duration::from_millis(delay.into())).ok());
        }
    };
    on_cleanup(stop);
    Effect::new(move |_| {
        if disabled.get() {
            hide();
        }
    });

    let open = Memo::new(move |_| shown.with(Option::is_some) && !disabled.get());
    let tip = StoredValue::new_local(None);
    let scrolled = StoredValue::new_local(None::<Closure<dyn FnMut()>>);
    Effect::new(move |_| {
        if !open.get() {
            return;
        }
        WARM.with_borrow_mut(Warmup::shown);
        tip.set_value(Some(mount_tip(shown, side, label, hint.clone())));
        let key = window_event_listener(ev::keydown, move |e| {
            if e.key() == "Escape" {
                hide();
            }
        });
        let blur = window_event_listener(ev::blur, move |_| hide());
        // прокрутка не всплывает: ловим на подходе
        let scroll = Closure::<dyn FnMut()>::new(hide);
        let _ = window().add_event_listener_with_callback_and_bool("scroll", scroll.as_ref().unchecked_ref(), true);
        scrolled.set_value(Some(scroll));
        on_cleanup(move || {
            WARM.with_borrow_mut(|warm| warm.hidden(now()));
            key.remove();
            blur.remove();
            if let Some(scroll) = scrolled.try_update_value(Option::take).flatten() {
                let _ = window().remove_event_listener_with_callback_and_bool("scroll", scroll.as_ref().unchecked_ref(), true);
            }
            drop(tip.try_update_value(Option::take));
        });
    });

    view! {
        <span class="tip-anchor" node_ref=anchor
            on:pointerenter=move |e| if e.pointer_type() != "touch" {
                show(anchor.get_untracked().and_then(|a| a.first_element_child()), at_once);
            }
            on:pointerleave=move |_| hide()
            on:pointerdown=move |_| if !at_once { hide() }
            on:click=move |_| if at_once { show(anchor.get_untracked().and_then(|a| a.first_element_child()), true) }
            on:focusin=move |e| {
                let target = event_target::<Element>(&e);
                if target.matches(":focus-visible").unwrap_or(false) {
                    show(Some(target), true);
                }
            }
            on:focusout=move |_| hide()>
            {children()}
        </span>
    }
}
