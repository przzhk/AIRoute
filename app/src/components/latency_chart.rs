use super::seg::watch_size;
use crate::kit::chart::{chart_geometry, Chart, PAD_LEFT, PAD_TOP};
use airoute_contract::LatencyPoint;
use leptos::prelude::*;
use leptos::svg::Svg;

fn label(chart: &Chart) -> String {
    match (chart.values.iter().min(), chart.values.iter().max()) {
        (Some(min), Some(max)) => format!("Задержка за 10 минут, от {min} до {max} мс"),
        _ => "Данных о задержке пока нет".into(),
    }
}

fn drawing(chart: Chart, width: f64, height: f64, live: bool, empty: &'static str) -> impl IntoView {
    let (left, middle) = (PAD_LEFT, PAD_LEFT + chart.cw / 2.0);
    let ticks = chart.ticks.iter().map(|&v| {
        let y = chart.y(v);
        view! {
            <g>
                <line class="grid" x1=left x2=width y1=y y2=y />
                <text class="axis" x=left - 8.0 y=y + 4.0 text-anchor="end">{v}</text>
            </g>
        }
    }).collect_view();
    let times = [("10 мин назад", left, "start"), ("5 мин", middle, "middle"), ("сейчас", width - 2.0, "end")]
        .map(|(text, x, anchor)| view! { <text class="axis" x=x y=height - 4.0 text-anchor=anchor>{text}</text> });
    let gaps = chart.gaps.iter().map(|g| view! { <rect class="gap" x=g.x y=PAD_TOP width=g.width height=chart.ch /> }).collect_view();
    let lines = chart
        .lines
        .iter()
        .map(|line| {
            let points = line.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
            view! { <polyline class="line" points=points /> }
        })
        .collect_view();
    let head = chart.head.filter(|_| live).map(|(x, y)| view! { <circle class="head" cx=x cy=y r="3.5" /> });
    let nothing = chart
        .lines
        .is_empty()
        .then(|| view! { <text class="axis" x=middle y=PAD_TOP + chart.ch / 2.0 text-anchor="middle">{empty}</text> });
    (ticks, times, gaps, lines, head, nothing)
}

/// График задержки за 10 минут: линия и отмеченные промежутки без связи.
#[component]
pub fn LatencyChart(
    #[prop(into)] points: Signal<Vec<LatencyPoint>>,
    /// Связь работает: у линии есть живой конец.
    #[prop(into)]
    live: Signal<bool>,
    /// Что написать, когда показывать нечего.
    #[prop(into)]
    empty: Signal<&'static str>,
) -> impl IntoView {
    let node = NodeRef::<Svg>::new();
    let size = RwSignal::new((0.0, 0.0));
    Effect::new(move |_| {
        let Some(svg) = node.get() else { return };
        let measured = svg.clone();
        watch_size(&svg, move || {
            let rect = measured.get_bounding_client_rect();
            let next = (rect.width(), rect.height());
            if size.try_get_untracked().is_some_and(|now| now != next) {
                size.set(next);
            }
        });
    });
    let chart = Memo::new(move |_| {
        let (width, height) = size.get();
        points.with(|points| chart_geometry(points, width, height, js_sys::Date::now() as i64))
    });

    view! {
        <svg class="plot" node_ref=node role="img" aria-label=move || chart.with(label)>
            {move || {
                let (width, height) = size.get();
                (width > 0.0).then(|| drawing(chart.get(), width, height, live.get(), empty.get()))
            }}
        </svg>
    }
}
