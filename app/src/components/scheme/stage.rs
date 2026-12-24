//! Ведёт поле от фазы к фазе. Заливка, линия, посадка станций запускаются вместе из одной пары чисел (scene),
//! поэтому всё разворачивается с того места, где его застали. В покое анимаций не остаётся.

use super::geometry::{tenth, Layout};
use super::scene::{arrived, at, plan, plan_fade, samples, Kind, Move, Scene};
use crate::kit::dom::{page_hidden, reduced_motion};
use crate::kit::motion::{animate, Frame, Timing};
use leptos::html::Div;
use leptos::prelude::*;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{Animation, CssStyleDeclaration, Element, HtmlElement, NodeList, SvgElement};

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
    let found = root.query_selector_all(selector).ok();
    let count = found.as_ref().map_or(0, NodeList::length);
    (0..count).filter_map(move |i| found.as_ref()?.item(i)?.dyn_into().ok())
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
    anims: Vec<Animation>,
}

impl Run {
    /// Что нарисовано в последнем кадре; None — движение уже кончилось. Время берётся у самой анимации:
    /// она начинается не сразу, а со следующего кадра.
    fn midway(&self) -> Option<Scene> {
        let elapsed = self.anims.first()?.current_time()?;
        (elapsed < self.motion.duration).then(|| at(&self.motion, elapsed))
    }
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
        let midway = running.as_ref().and_then(Run::midway);
        let from = midway.or(self.last.map(|(_, scene)| scene));
        running.iter().flat_map(|r| &r.anims).for_each(Animation::cancel);
        set(&list, l, to);
        // первое появление, новые размеры или скрытое окно: сразу конечный вид
        let changed = self.last.replace((bucket, to)).is_some_and(|(was, _)| was != bucket || midway.is_some());
        let Some(from) = from.filter(|_| changed && !page_hidden()) else { return };

        let motion = if reduced_motion() { plan_fade(from, to) } else { plan(from, to) };
        let anims = match motion.kind {
            Kind::Rest => return,
            Kind::Fade => fade(root, l, &motion),
            _ => ride(root, l, &motion, list),
        };
        self.run = Some(Run { motion, anims });
    }
}

/// Заливка, линия и станции едут вместе.
fn ride(root: &Element, l: &Layout, motion: &Move, list: Vec<Part>) -> Vec<Animation> {
    let forward = matches!(motion.kind, Kind::Flood | Kind::Recover);
    let settling = forward.then(|| settling(root)).into_iter().flatten();
    let times = samples(motion);
    let scenes: Vec<Scene> = times.iter().map(|&t| at(motion, t)).collect();
    let timing = Timing { duration: motion.duration, easing: "linear", fill: "backwards" };
    list.into_iter()
        .chain(settling)
        .map(|Part { el, look }| {
            let frames = scenes.iter().zip(&times).map(|(&s, &t)| -> Frame {
                vec![(look.names().1, look.value(l, s).into()), ("offset", (t / motion.duration).into())]
            });
            animate(&el, frames, &timing)
        })
        .collect()
}

/// Без движения цвет не разливается, а проявляется на всём поле.
fn fade(root: &Element, l: &Layout, motion: &Move) -> Vec<Animation> {
    let full = circle(radius(l), l.sw_x, l.base);
    let frame = |opacity: f64| -> Frame { vec![("clipPath", full.as_str().into()), ("opacity", opacity.into())] };
    let timing = Timing { duration: motion.duration, easing: "linear", fill: "none" };
    all(root, "[data-flood]").map(|field| animate(&field, [frame(motion.from.flood), frame(motion.to.flood)], &timing)).collect()
}

/// key меняется вместе с набором станций: тогда на поле новые элементы, и им нужен свой стиль.
pub fn use_stage(root: NodeRef<Div>, layout: Memo<Option<Layout>>, bucket: Memo<Bucket>, key: Memo<String>) {
    let stage = Rc::new(RefCell::new(Stage::default()));
    Effect::new(move |_| {
        let (l, bucket) = (layout.get(), bucket.get());
        // именно чтение: Memo, который никто не читал, о переменах не сообщает
        key.with(|_| ());
        let (Some(el), Some(l)) = (root.get(), l) else { return };
        let stage = Rc::clone(&stage);
        // разметка этого же изменения встаёт следом за эффектом: ждём её, кадр ещё не нарисован
        queue_microtask(move || stage.borrow_mut().turn(&el, &l, bucket));
    });
}
