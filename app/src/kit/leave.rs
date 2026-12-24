//! Приход, уход и переезд узлов, которыми распоряжается Leptos. Убранное из данных он выбрасывает сразу,
//! поэтому на месте ушедшего остаётся его копия: она вне потока, доигрывает уход и удаляется.
//! Соседи при этом уже стоят по-новому и доезжают туда сдвигом.
//!
//! Порядок один и тот же: снять `Places`, позвать `leave` для уходящих, поменять данные, позвать `slide`.

use crate::kit::dom::reduced_motion;
use crate::kit::motion::{animate, Frame, Timing};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Element, HtmlElement};

/// Вычисленные стили узла по имени свойства.
fn computed(el: &Element) -> impl Fn(&str) -> String {
    let style = window().get_computed_style(el).ok().flatten();
    move |name| style.as_ref().and_then(|s| s.get_property_value(name).ok()).unwrap_or_default()
}

fn pixels(value: &str) -> f64 {
    value.trim().trim_end_matches("px").parse().unwrap_or(0.0)
}

/// Сдвиг из вычисленного transform: «none» или «matrix(a, b, c, d, x, y)».
fn matrix_shift(transform: &str) -> (f64, f64) {
    let Some(values) = transform.strip_prefix("matrix(").and_then(|m| m.strip_suffix(')')) else { return (0.0, 0.0) };
    let mut last = values.rsplit(',').map(pixels);
    let y = last.next().unwrap_or(0.0);
    (last.next().unwrap_or(0.0), y)
}

/// Сдвиг из вычисленного translate: «none», «3px» или «3px -4px».
fn translate_shift(translate: &str) -> (f64, f64) {
    let mut parts = translate.split_whitespace().map(pixels);
    let x = parts.next().unwrap_or(0.0);
    (x, parts.next().unwrap_or(0.0))
}

/// Где узел стоит по разметке, без собственных transform и translate. От окна, px.
fn place(el: &Element) -> (f64, f64) {
    let style = computed(el);
    let rect = el.get_bounding_client_rect();
    let (tx, ty) = matrix_shift(&style("transform"));
    let (mx, my) = translate_shift(&style("translate"));
    // от середины: нажатая кнопка чуть уменьшена, а середина стоит на месте
    (
        rect.x() + rect.width() / 2.0 - tx - mx - pixels(&style("width")) / 2.0,
        rect.y() + rect.height() / 2.0 - ty - my - pixels(&style("height")) / 2.0,
    )
}

fn set(el: &HtmlElement, name: &str, value: &str) {
    let _ = el.style().set_property(name, value);
}

/// Подвинуть копию так, чтобы по разметке она оказалась в точке at.
fn pin(ghost: &HtmlElement, at: (f64, f64)) {
    let now = place(ghost);
    let inline = |name| pixels(&ghost.style().get_property_value(name).unwrap_or_default());
    set(ghost, "left", &format!("{}px", inline("left") + at.0 - now.0));
    set(ghost, "top", &format!("{}px", inline("top") + at.1 - now.1));
}

/// Пройти оригинал и копию разом: копия повторяет его узел в узел.
fn walk(original: &Element, copy: &Element, visit: &impl Fn(&Element, &Element)) {
    visit(original, copy);
    let mut pair = (original.first_element_child(), copy.first_element_child());
    while let (Some(a), Some(b)) = pair {
        walk(&a, &b, visit);
        pair = (a.next_element_sibling(), b.next_element_sibling());
    }
}

fn shifted((x, y): (f64, f64)) -> (&'static str, wasm_bindgen::JsValue) {
    ("transform", format!("translate({x}px, {y}px)").into())
}

/// Приход: проявиться, доехав из сдвига from (px). Звать, как только узел появился.
pub fn enter(el: &Element, from: (f64, f64), timing: &Timing) {
    let mut start: Frame = vec![("opacity", 0.into())];
    let mut end: Frame = vec![("opacity", 1.into())];
    if !reduced_motion() {
        start.push(shifted(from));
        end.push(shifted((0.0, 0.0)));
    }
    animate(el, [start, end], timing);
}

/// Уход: копия узла растворяется, отъезжая на сдвиг to (px). Звать, пока узел ещё в разметке.
/// Прерванный приход уходит из того положения, где его застали.
pub fn leave(el: &Element, to: (f64, f64), timing: &Timing) {
    let Some(ghost) = el.clone_node_with_deep(true).ok().and_then(|node| node.dyn_into::<HtmlElement>().ok()) else { return };
    let was = computed(el);
    let (mx, my) = translate_shift(&was("translate"));
    let (x, y) = place(el);
    let at = (x + mx, y + my);
    let _ = ghost.set_attribute("aria-hidden", "true");
    let _ = ghost.set_attribute("inert", "");
    // радиокнопка копии с тем же именем сняла бы отметку с настоящей
    walk(el, &ghost, &|_, copy| {
        if copy.get_attribute("type").as_deref() == Some("radio") {
            let _ = copy.remove_attribute("name");
        }
    });
    let fixed = [("position", "absolute"), ("margin", "0"), ("left", "0px"), ("top", "0px"), ("transition", "none")];
    let kept = [("translate", "none"), ("transform", "none")];
    fixed.iter().chain(&kept).for_each(|(name, value)| set(&ghost, name, value));
    // цвет наведения у копии пропал бы
    ["width", "height", "color", "opacity"].iter().for_each(|name| set(&ghost, name, &was(name)));
    let _ = el.before_with_node_1(&ghost);
    pin(&ghost, at);
    set(&ghost, "transform", &was("transform"));
    walk(el, &ghost, &|original, copy| {
        if original.scroll_top() != 0 {
            copy.set_scroll_top(original.scroll_top());
        }
    });
    // перемена в разметке может сдвинуть сам контейнер (он по центру и прижат к низу): копия остаётся на месте
    let pinned = ghost.clone();
    request_animation_frame(move || pin(&pinned, at));

    let mut start: Frame = vec![("opacity", was("opacity").into())];
    let mut end: Frame = vec![("opacity", 0.into())];
    if !reduced_motion() {
        start.push(("transform", was("transform").into()));
        end.push(shifted(to));
    }
    let run = animate(&ghost, [start, end], &Timing { fill: "forwards", ..*timing });
    spawn_local(async move {
        if let Ok(finished) = run.finished() {
            let _ = JsFuture::from(finished).await;
        }
        ghost.remove();
    });
}

/// Где соседи стояли до перемены в разметке.
pub struct Places(Vec<(Element, (f64, f64))>);

impl Places {
    /// Дети узла, кроме уходящих копий.
    pub fn of(parent: &Element) -> Places {
        let mut places = vec![];
        let mut next = parent.first_element_child();
        while let Some(child) = next {
            next = child.next_element_sibling();
            if !child.has_attribute("inert") {
                let at = place(&child);
                places.push((child, at));
            }
        }
        Places(places)
    }

    /// Доехать из запомненных мест в новые. Звать после перемены данных: отрисовки дождётся сам.
    /// Едет свойство translate, оно складывается с приходом (transform), а новый переезд начинается
    /// из того, что видно сейчас, поэтому прерванное движение продолжается без скачка.
    pub fn slide(self, duration: f64) {
        if reduced_motion() {
            return;
        }
        request_animation_frame(move || {
            for (el, (x, y)) in self.0.iter().filter(|(el, _)| el.is_connected()) {
                let (nx, ny) = place(el);
                if (x - nx).abs() < 0.5 && (y - ny).abs() < 0.5 {
                    continue;
                }
                let (mx, my) = translate_shift(&computed(el)("translate"));
                let from: Frame = vec![("translate", format!("{}px {}px", mx + x - nx, my + y - ny).into())];
                animate(el, [from, vec![("translate", "0px 0px".into())]], &Timing::out(duration));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifts_are_read_from_computed_styles() {
        assert_eq!(matrix_shift("none"), (0.0, 0.0));
        assert_eq!(matrix_shift("matrix(1, 0, 0, 1, -3, 6.5)"), (-3.0, 6.5));
        assert_eq!(matrix_shift("matrix(0.97, 0, 0, 0.97, 0, 0)"), (0.0, 0.0));
        assert_eq!(translate_shift("none"), (0.0, 0.0));
        assert_eq!(translate_shift("24px"), (24.0, 0.0));
        assert_eq!(translate_shift("0px -47.6px"), (0.0, -47.6));
    }
}
