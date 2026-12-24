//! Раскрытие без анимации высоты: место меняется сразу, содержимое открывается обрезкой,
//! а то, что ниже, доезжает сдвигом. Нажатие посреди движения разворачивает его с того же места.

use crate::kit::dom::reduced_motion;
use crate::kit::motion::{animate, revealed, Frame, Timing, CLOSE, EASE_OUT, OPEN};
use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Animation, Element};

pub struct Disclosure {
    /// Раскрываемый блок.
    pub node: NodeRef<Div>,
    /// Пока true, блок должен быть в разметке.
    pub mounted: Signal<bool>,
}

struct Run {
    opening: bool,
    from: f64,
    body: Animation,
    others: Vec<Animation>,
}

impl Run {
    /// Какая доля раскрыта прямо сейчас.
    fn shown(&self) -> f64 {
        let progress = self.body.effect().and_then(|effect| effect.get_computed_timing().get_progress());
        revealed(self.opening, self.from, progress.unwrap_or(1.0))
    }

    fn cancel(&self) {
        self.body.cancel();
        self.others.iter().for_each(Animation::cancel);
    }
}

/// Всё, что стоит ниже блока до конца прокручиваемой страницы: оно должно ехать вслед за раскрытием.
fn below(el: &Element) -> Vec<Element> {
    let mut list = vec![];
    let mut node = Some(el.clone());
    while let Some(current) = node.filter(|n| !n.class_list().contains("page")) {
        let mut next = current.next_element_sibling();
        while let Some(sibling) = next {
            next = sibling.next_element_sibling();
            if sibling.tag_name() != "DIALOG" {
                list.push(sibling);
            }
        }
        node = current.parent_element();
    }
    list
}

pub fn use_disclosure(open: Signal<bool>) -> Disclosure {
    let node = NodeRef::<Div>::new();
    let mounted = RwSignal::new(open.get_untracked());
    let was = StoredValue::new(open.get_untracked());
    let run = StoredValue::new_local(None::<Run>);

    Effect::new(move |_| {
        let open = open.get();
        if open && !mounted.get_untracked() {
            mounted.set(true);
        }
        let el = node.get();
        if was.get_value() == open {
            return;
        }
        // только что открытый блок ещё не в разметке: эффект повторится, когда он появится
        let Some(el) = el.filter(|el| el.is_connected()) else { return };
        was.set_value(open);

        // на какой доле раскрытия застало нажатие
        let from = match run.try_update_value(Option::take).flatten() {
            Some(previous) => {
                let shown = previous.shown();
                previous.cancel();
                shown
            }
            None if open => 0.0,
            None => 1.0,
        };
        let to = if open { 1.0 } else { 0.0 };
        let timing = Timing { duration: if open { OPEN } else { CLOSE }, easing: EASE_OUT, fill: "both" };
        let still = reduced_motion();
        let height = f64::from(el.offset_height());
        let shown = |f: f64| -> Frame {
            if still {
                vec![("opacity", f.into())]
            } else {
                vec![("clipPath", format!("inset(0 0 {}% 0)", (1.0 - f) * 100.0).into()), ("opacity", (0.4 + 0.6 * f).into())]
            }
        };
        let body = animate(&el, [shown(from), shown(to)], &timing);
        let shifted = |f: f64| -> Frame { vec![("transform", format!("translateY({}px)", (f - 1.0) * height).into())] };
        let others = if still { vec![] } else { below(&el).iter().map(|s| animate(s, [shifted(from), shifted(to)], &timing)).collect() };

        let finished = body.finished();
        run.set_value(Some(Run { opening: open, from, body, others }));
        leptos::task::spawn_local_scoped(async move {
            // отмена отклоняет обещание: значит, движение уже развернули
            let Ok(finished) = finished else { return };
            if JsFuture::from(finished).await.is_err() {
                return;
            }
            let Some(done) = run.try_update_value(Option::take).flatten() else { return };
            // сначала убрать блок, потом снять движение: иначе он мигнёт целиком на один кадр
            if !open {
                mounted.set(false);
                leptos::task::tick().await;
            }
            done.cancel();
        });
    });
    // то, что ниже, переживает блок: без этого оно осталось бы сдвинутым
    on_cleanup(move || {
        if let Some(run) = run.try_update_value(Option::take).flatten() {
            run.cancel();
        }
    });

    Disclosure { node, mounted: mounted.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disclosure_turns_back_from_where_it_was_caught() {
        assert_eq!(revealed(true, 0.0, 0.5), 0.5);
        // открывали, развернули на половине, закрывают: с половины до нуля
        assert_eq!(revealed(false, 0.5, 0.5), 0.25);
        assert_eq!(revealed(false, 1.0, 1.0), 0.0);
    }
}
