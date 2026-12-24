//! Ведёт поле от фазы к фазе. Заливка, линия, посадка станций запускаются вместе из одной пары чисел (scene),
//! поэтому всё разворачивается с того места, где его застали. В покое анимаций не остаётся.

use super::geometry::{tenth, Layout};
use super::scene::{arrived, at, plan, samples, Kind, Move, Scene};
use crate::kit::dom::{page_hidden, reduced_motion};
use crate::kit::motion::{animate, Frame, Timing};
use leptos::html::Div;
use leptos::prelude::*;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{Animation, CssStyleDeclaration, Element, HtmlElement, SvgElement};

#[wasm_bindgen]
extern "C" {
    // те же часы, по которым идут анимации
    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn performance_now() -> f64;
    // списка найденных элементов в наборе web-sys этого окна нет
    type Root;
    #[wasm_bindgen(method, js_name = querySelectorAll)]
    fn query_all(this: &Root, selector: &str) -> JsValue;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Off,
    Wait,
    Open,
    Cut,
}

/// Докуда по линии доходят чернила: до преграды перед прокси или до самой дальней станции.
fn reach_of(bucket: Bucket, l: &Layout) -> f64 {
    match bucket {
        Bucket::Off => 0.0,
        // пока проверяем, край доходит до самого прокси; обрыв останавливается перед ним, у преграды
        Bucket::Wait => l.proxy_x - l.pc_x,
        Bucket::Cut => l.stop_x - l.pc_x,
        Bucket::Open => {
            let stations = l.branches.iter().map(|b| (l.tile_x + l.tile - l.pc_x).hypot(b.y - l.base));
            stations.fold(l.fork_x - l.pc_x, f64::max).ceil() + 24.0
        }
    }
}

fn scene_of(bucket: Bucket, l: &Layout) -> Scene {
    let flood = if matches!(bucket, Bucket::Open | Bucket::Cut) { 1.0 } else { 0.0 };
    Scene { flood, reach: reach_of(bucket, l) }
}

/// Круг заливки, который из выключателя накрывает всё поле.
fn radius(l: &Layout) -> f64 {
    l.sw_x.max(l.w - l.sw_x).hypot(l.base.max(l.h - l.base)).ceil() + 2.0
}

fn circle(radius: f64, x: f64, y: f64) -> String {
    format!("circle({radius}px at {x}px {y}px)")
}

/// Чем элемент поля отвечает на сцену.
#[derive(Clone, Copy)]
enum Look {
    Flood,
    Reach,
    /// Проявляется, когда линия доходит на столько пикселей от компьютера.
    Landing(f64),
    /// Станция чуть подаётся вперёд, когда до неё доходит линия.
    Settle(f64),
}

impl Look {
    /// Имя свойства в стиле и в кадре анимации.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Look::Flood | Look::Reach => ("clip-path", "clipPath"),
            Look::Landing(_) => ("opacity", "opacity"),
            Look::Settle(_) => ("transform", "transform"),
        }
    }

    fn value(self, l: &Layout, s: Scene) -> String {
        match self {
            Look::Flood => circle(tenth(s.flood * radius(l)), l.sw_x, l.base),
            Look::Reach => circle(tenth(s.reach), l.pc_x, l.base),
            Look::Landing(distance) => arrived(s.reach, distance).to_string(),
            Look::Settle(distance) => format!("scale({})", 1.0 + 0.06 * (PI * arrived(s.reach, distance)).sin()),
        }
    }
}

struct Part {
    el: Element,
    look: Look,
}

fn all(root: &Element, selector: &str) -> impl Iterator<Item = Element> + 'static {
    let found = js_sys::Array::from(&root.unchecked_ref::<Root>().query_all(selector));
    found.into_iter().filter_map(|el| el.dyn_into().ok())
}

fn distance_in(el: &Element, attr: &str) -> f64 {
    el.get_attribute(attr).and_then(|v| v.parse().ok()).unwrap_or_default()
}

fn parts(root: &Element) -> Vec<Part> {
    let flood = all(root, "[data-flood]").map(|el| Part { el, look: Look::Flood });
    let reach = all(root, "[data-reach]").map(|el| Part { el, look: Look::Reach });
    let landing = all(root, "[data-at]").map(|el| Part { look: Look::Landing(distance_in(&el, "data-at")), el });
    flood.chain(reach).chain(landing).collect()
}

/// Только на ходу: в покое свой стиль станции не нужен.
fn settling(root: &Element) -> impl Iterator<Item = Part> {
    all(root, "[data-settle]").map(|el| Part { look: Look::Settle(distance_in(&el, "data-settle")), el })
}

fn style_of(el: &Element) -> Option<CssStyleDeclaration> {
    el.dyn_ref::<HtmlElement>().map(HtmlElement::style).or_else(|| el.dyn_ref::<SvgElement>().map(SvgElement::style))
}

fn set(parts: &[Part], l: &Layout, scene: Scene) {
    for Part { el, look } in parts {
        if let Some(style) = style_of(el) {
            let _ = style.set_property(look.names().0, &look.value(l, scene));
        }
    }
}

struct Run {
    motion: Move,
    start: f64,
    anims: Vec<Animation>,
}

#[derive(Default)]
struct Stage {
    run: Option<Run>,
    last: Option<(Bucket, Scene)>,
}

impl Stage {
    fn turn(&mut self, root: &Element, l: &Layout, bucket: Bucket) {
        let to = scene_of(bucket, l);
        let list = parts(root);
        let running = self.run.take();
        // что на экране прямо сейчас: середина прошлого движения или то, чем оно кончилось
        let midway = running.as_ref().and_then(|r| {
            let elapsed = performance_now() - r.start;
            (elapsed < r.motion.duration).then(|| at(&r.motion, elapsed))
        });
        let from = midway.or(self.last.map(|(_, scene)| scene));
        running.iter().flat_map(|r| &r.anims).for_each(Animation::cancel);
        set(&list, l, to);
        // первое появление, новые размеры или скрытое окно: сразу конечный вид
        let changed = self.last.replace((bucket, to)).is_some_and(|(was, _)| was != bucket || midway.is_some());
        let Some(from) = from.filter(|_| changed && !page_hidden()) else { return };

        if reduced_motion() {
            fade(root, l, from, to);
            return;
        }
        let motion = plan(from, to);
        if motion.kind == Kind::Rest {
            return;
        }
        let forward = matches!(motion.kind, Kind::Flood | Kind::Recover);
        let settling = forward.then(|| settling(root)).into_iter().flatten();
        let times = samples(&motion);
        let scenes: Vec<Scene> = times.iter().map(|&t| at(&motion, t)).collect();
        let timing = Timing { duration: motion.duration, easing: "linear", fill: "backwards" };
        let anims = list
            .into_iter()
            .chain(settling)
            .map(|Part { el, look }| {
                let frames = scenes.iter().zip(&times).map(|(&s, &t)| -> Frame {
                    vec![(look.names().1, look.value(l, s).into()), ("offset", (t / motion.duration).into())]
                });
                animate(&el, frames, &timing)
            })
            .collect();
        self.run = Some(Run { motion, start: performance_now(), anims });
    }
}

/// Без движения цвет не разливается, а проявляется на всём поле.
fn fade(root: &Element, l: &Layout, from: Scene, to: Scene) {
    if from.flood == to.flood {
        return;
    }
    let Ok(Some(field)) = root.query_selector("[data-flood]") else { return };
    let full = circle(radius(l), l.sw_x, l.base);
    let frame = |opacity: f64| -> Frame { vec![("clipPath", full.as_str().into()), ("opacity", opacity.into())] };
    animate(&field, [frame(from.flood), frame(to.flood)], &Timing { duration: 200.0, easing: "linear", fill: "none" });
}

/// key меняется вместе с набором станций: тогда на поле новые элементы, и им нужен свой стиль.
pub fn use_stage(root: NodeRef<Div>, layout: Memo<Option<Layout>>, bucket: Memo<Bucket>, key: Memo<String>) {
    let stage = Rc::new(RefCell::new(Stage::default()));
    Effect::new(move |_| {
        let (l, bucket) = (layout.get(), bucket.get());
        key.track();
        let (Some(el), Some(l)) = (root.get(), l) else { return };
        let stage = Rc::clone(&stage);
        // разметка этого же изменения встаёт следом за эффектом: ждём её, кадр ещё не нарисован
        queue_microtask(move || stage.borrow_mut().turn(&el, &l, bucket));
    });
}
