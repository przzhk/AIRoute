//! Капсулы трафика: по одной на ветку, только когда её счётчики действительно выросли. Без трафика не движется ничего.

use super::geometry::{length, Layout, Pt};
use super::stations::Station;
use crate::kit::activity::active;
use crate::kit::dom::{page_hidden, reduced_motion};
use crate::kit::motion::{animate, Frame, Timing};
use crate::store::Store;
use airoute_contract::HostStat;
use leptos::html::Div;
use leptos::prelude::*;
use std::f64::consts::PI;
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::Element;

fn launch(layer: &Element, points: &[Pt]) {
    let total = length(points);
    let mut frames: Vec<Frame> = vec![];
    let mut done = 0.0;
    for step in points.windows(2) {
        let ((px, py), (x, y)) = (step[0], step[1]);
        let angle = (y - py).atan2(x - px) * (180.0 / PI);
        let pose = |cx: f64, cy: f64, offset: f64| -> Frame {
            vec![("transform", format!("translate({cx}px,{cy}px) rotate({angle}deg)").into()), ("offset", offset.into())]
        };
        frames.push(pose(px, py, done / total));
        done += (x - px).hypot(y - py);
        frames.push(pose(x, y, (done / total).min(1.0)));
    }
    let Ok(el) = document().create_element("i") else { return };
    el.set_class_name("cap");
    if layer.append_child(&el).is_err() {
        return;
    }
    let timing = Timing { duration: (total * 1.7).clamp(800.0, 1500.0), easing: "linear", fill: "none" };
    let finished = animate(&el, frames, &timing).finished();
    spawn_local(async move {
        if let Ok(finished) = finished {
            // отменённая анимация тоже убирает капсулу
            let _ = JsFuture::from(finished).await;
        }
        el.remove();
    });
}

pub fn use_capsules(layer: NodeRef<Div>, layout: Memo<Option<Layout>>, stations: Memo<Vec<Station>>, flowing: Memo<bool>) {
    let stats = Store::get().stats;
    let prev = StoredValue::new(None::<Vec<HostStat>>);
    Effect::new(move |seen: Option<()>| {
        let hosts = stats.with(|stats| stats.as_ref().map(|s| s.hosts.clone()));
        // то, что лежало к появлению поля, не отсчёт: неизвестно, когда прошли эти байты
        let (Some(()), Some(hosts)) = (seen, hosts) else { return };
        let (moved, targets) = stations.with_untracked(|list| {
            let moved = prev.with_value(|prev| active(prev.as_deref(), &hosts, list.iter().map(|s| s.domains.as_slice())));
            let targets: Vec<bool> = list.iter().map(|s| s.on && !s.frozen).collect();
            (moved, targets)
        });
        prev.set_value(Some(hosts));
        let (Some(el), Some(l)) = (layer.get_untracked(), layout.get_untracked()) else { return };
        if !flowing.get_untracked() || page_hidden() || reduced_motion() {
            return;
        }
        for i in moved.into_iter().filter(|&i| targets[i]) {
            if let Some(branch) = l.branches.get(i) {
                let points: Vec<Pt> = std::iter::once((l.pc_x, l.base)).chain(branch.points.iter().copied()).collect();
                launch(&el, &points);
            }
        }
    });
    // линия оборвалась или раскладка сменилась: то, что ещё в пути, убирается
    Effect::new(move |_| {
        // именно чтение: Memo, который никто не читал, о переменах не сообщает
        layout.with(|_| ());
        flowing.with(|_| ());
        if let Some(el) = layer.get_untracked() {
            el.set_text_content(None);
        }
    });
}
