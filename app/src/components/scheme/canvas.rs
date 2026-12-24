//! Общее полотно большой схемы и мини-окна: фон, заливка состояния, линии, компьютер, выключатель и прокси.

use super::geometry::Layout;
use super::lines::{InkLines, LiveEdge, LooseLines, RestLines};
use super::stage::{use_stage, Bucket};
use super::stations::Station;
use super::words::proxy_label;
use crate::components::flag::Flag;
use crate::components::ico::{Ico, Icon};
use crate::components::power_pill::PowerPill;
use crate::kit::format::country_name;
use crate::store::St;
use airoute_contract::LinkPhase;
use leptos::html::Div;
use leptos::prelude::*;

fn bucket_of(phase: LinkPhase) -> Bucket {
    match phase {
        LinkPhase::Off => Bucket::Off,
        LinkPhase::Starting | LinkPhase::Checking => Bucket::Wait,
        LinkPhase::Online => Bucket::Open,
        LinkPhase::Reconnecting | LinkPhase::Offline | LinkPhase::Blocked => Bucket::Cut,
    }
}

/// Что помнит поле о прошлой фазе.
#[derive(Clone, Copy, PartialEq)]
struct Paint {
    coloured: bool,
    /// Цвет стекающей заливки остаётся тем, каким был.
    tone: &'static str,
    /// Цвет меняется на уже залитом поле: тона перетекают один в другой.
    mix: bool,
    /// После обрыва ободы не бледнеют на тот миг, пока линия снова идёт к станциям.
    recovered: bool,
}

impl Paint {
    fn next(prev: Option<&Paint>, phase: LinkPhase) -> Paint {
        let bucket = bucket_of(phase);
        let coloured = matches!(bucket, Bucket::Open | Bucket::Cut);
        let tone = match phase {
            _ if !coloured => prev.map_or("lime", |p| p.tone),
            LinkPhase::Reconnecting | LinkPhase::Offline => "amber",
            LinkPhase::Blocked => "coral",
            _ => "lime",
        };
        Paint {
            coloured,
            tone,
            mix: coloured && prev.map_or(coloured, |p| p.coloured),
            recovered: bucket == Bucket::Cut || bucket == Bucket::Open && prev.is_some_and(|p| p.recovered),
        }
    }
}

#[component]
pub fn Canvas<L, V>(
    node: NodeRef<Div>,
    layout: Memo<Option<Layout>>,
    stations: Memo<Vec<Station>>,
    #[prop(into)] on_toggle: Callback<()>,
    /// Без него прокси на линии не нажимается.
    #[prop(optional, into)]
    on_proxy: Option<Callback<()>>,
    /// Текст поля; второй раз (true) рисуется внутри заливки.
    labels: L,
    /// Поле мини-окна: за него можно тащить окно.
    #[prop(optional)]
    small: bool,
    #[prop(optional)] children: Option<ChildrenFn>,
) -> impl IntoView
where
    L: Fn(Memo<Layout>, bool) -> V + Copy + Send + Sync + 'static,
    V: IntoView + 'static,
{
    let st = St::get();
    let phase = st.pick(|s| s.link.phase);
    let bucket = Memo::new(move |_| bucket_of(phase.get()));
    let key = Memo::new(move |_| stations.with(|list| list.iter().map(|s| format!("{}{},", s.id.key(), u8::from(s.on))).collect()));
    use_stage(node, layout, bucket, key);

    let paint = Memo::new(move |prev| Paint::next(prev, phase.get()));
    let ready = Memo::new(move |_| layout.with(Option::is_some));
    let l = Memo::new(move |_| layout.get().unwrap_or_default());
    let children = StoredValue::new(children);

    view! {
        <div node_ref=node class=if small { "scheme small" } else { "scheme" } data-phase=move || phase_name(phase.get())
            data-lit=move || paint.get().coloured.then_some("true") data-tone=move || paint.get().tone
            data-inked=move || paint.get().recovered.then_some("true") data-tauri-drag-region=small.then_some("true")>
            <Show when=move || ready.get()>
                <RestLines layout=l stations=stations off=Memo::new(move |_| phase.get() == LinkPhase::Off) />
                <LiveEdge layout=l stations=stations />
                {labels(l, false)}
                <div class="flood" data-flood="true" data-mix=move || paint.get().mix.then_some("true")>
                    <i class="tone lime"></i><i class="tone amber"></i><i class="tone coral"></i>
                    <InkLines layout=l stations=stations broken=Memo::new(move |_| bucket.get() == Bucket::Cut) />
                    {labels(l, true)}
                </div>
                <Show when=move || phase.get() != LinkPhase::Off><LooseLines layout=l stations=stations /></Show>
                {children.with_value(|c| c.as_ref().map(|c| c()))}
                <Nodes layout=l on_toggle=on_toggle on_proxy=on_proxy />
            </Show>
        </div>
    }
}

fn phase_name(phase: LinkPhase) -> &'static str {
    match phase {
        LinkPhase::Off => "off",
        LinkPhase::Starting => "starting",
        LinkPhase::Online => "online",
        LinkPhase::Checking => "checking",
        LinkPhase::Reconnecting => "reconnecting",
        LinkPhase::Offline => "offline",
        LinkPhase::Blocked => "blocked",
    }
}

/// Узлы на главной линии: компьютер, выключатель, преграда и прокси.
#[component]
fn Nodes(layout: Memo<Layout>, on_toggle: Callback<()>, on_proxy: Option<Callback<()>>) -> impl IntoView {
    let st = St::get();
    let phase = st.pick(|s| s.link.phase);
    let on = st.pick(|s| s.on);
    let code = st.pick(|s| s.country.clone());
    let px = move |read: fn(&Layout) -> f64| move || format!("{}px", layout.with(read));
    let title = Memo::new(move |_| {
        let under = code.with(|code| proxy_label(phase.get(), &country_name(code)));
        if under == "Прокси" {
            under
        } else {
            format!("Прокси: {under}")
        }
    });
    let ring = move || layout.with(|l| (l.proxy_x - l.proxy_r - l.pc_x).to_string());
    let size = Signal::derive(move || layout.with(|l| l.proxy_r));
    let diameter = px(|l| l.proxy_r * 2.0);
    let flag = move || view! {
        <i class="ring" data-at=ring></i>
        <Flag code=code size=size />
    };
    let hop = match on_proxy {
        Some(open) => view! {
            <button type="button" class="spot hop" on:click=move |_| open.run(()) aria-label=move || format!("{}. Открыть список", title.get())
                title=move || title.get() style:left=px(|l| l.proxy_x) style:top=px(|l| l.base) style:width=diameter style:height=diameter>
                {flag()}
            </button>
        }
        .into_any(),
        None => view! {
            <span class="spot hop" title=move || title.get() style:left=px(|l| l.proxy_x) style:top=px(|l| l.base) style:width=diameter style:height=diameter>
                {flag()}
            </span>
        }
        .into_any(),
    };
    view! {
        <span class="spot pc" style:left=px(|l| l.pc_x) style:top=px(|l| l.base) style:width=px(|l| l.pc_size) style:height=px(|l| l.pc_size)
            title="Этот компьютер">
            <Ico icon=Icon::COMPUTER />
        </span>
        <span class="spot sw-at" style:left=px(|l| l.sw_x) style:top=px(|l| l.base)>
            <PowerPill on=on on_toggle=on_toggle label="AIRoute: вести программы ИИ через прокси" />
        </span>
        <span class="barrier" style:left=px(|l| l.bar_x) style:top=px(|l| l.base) data-on=move || (phase.get() == LinkPhase::Blocked).then_some("true")
            aria-hidden="true"></span>
        {hop}
    }
}
