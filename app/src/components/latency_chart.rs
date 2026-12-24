use crate::kit::chart::{chart_geometry, Chart};
use crate::kit::dom::watch_size;
use airoute_contract::LatencyPoint;
use leptos::prelude::*;
use leptos::svg::Svg;

fn label(chart: &Chart) -> String {
    match (chart.values.iter().min(), chart.values.iter().max()) {
        (Some(min), Some(max)) => format!("Задержка за 10 минут, от {min} до {max} мс"),
        _ => "Данных о задержке пока нет".into(),
    }
}

fn drawing(chart: Chart, width: f64, live: bool) -> impl IntoView {
    let height = chart.height;
    let grid = [0.0, height / 2.0, height].map(|y| view! { <line class="grid" x1="0" x2=width y1=y y2=y /> });
    let gaps = chart.gaps.iter().map(|g| view! { <rect class="gap" x=g.x y="0" width=g.width height=height rx="4" /> }).collect_view();
    let lines = chart
        .lines
        .iter()
        .map(|line| {
            let points = line.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
            view! { <polyline class="line" points=points /> }
        })
        .collect_view();
    let head = chart.head.filter(|_| live).map(|(x, y)| view! { <circle class="head" cx=x cy=y r="5" /> });
    (gaps, grid, lines, head)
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
    let nothing = Memo::new(move |_| chart.with(|c| c.lines.is_empty()));

    view! {
        <div class="plot">
            <svg node_ref=node role="img" aria-label=move || chart.with(label)>
                {move || {
                    let (width, _) = size.get();
                    (width > 0.0).then(|| drawing(chart.get(), width, live.get()))
                }}
            </svg>
            <Show when=move || nothing.get() fallback=move || view! { <span class="max" aria-hidden="true">{move || chart.with(|c| c.max)}" мс"</span> }>
                <span class="empty-plot">{move || empty.get()}</span>
            </Show>
        </div>
    }
}
