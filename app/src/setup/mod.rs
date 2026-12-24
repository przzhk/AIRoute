//! Мастер первой настройки. Открывается сам, пока нет прокси, и снова из настроек.

pub mod apps_step;
pub mod power_step;
pub mod proxy_step;
pub mod restart_list;
pub mod screen;
pub mod tool_offers;

use crate::components::ico::{Ico, Icon};
use crate::kit::dom::reduced_motion;
use crate::kit::leave::leave;
use crate::kit::motion::{animate, Frame, Timing, EASE_OUT};
use crate::store::{St, Store};
use airoute_contract::LinkPhase;
use apps_step::AppsStep;
use leptos::html::Div;
use leptos::prelude::*;
use power_step::PowerStep;
use proxy_step::ProxyStep;
use wasm_bindgen::JsCast;
use web_sys::{Element, FocusOptions, HtmlElement};

const STEPS: [&str; 3] = ["Прокси", "Программы", "Включение"];
const LAST: usize = STEPS.len() - 1;
/// На сколько px шаг отъезжает при уходе и откуда приезжает.
const SHIFT: f64 = 8.0;
/// Сколько кадров ждать заголовок нового шага.
const AIM_FRAMES: u32 = 10;

/// Откуда приезжает новый шаг.
#[derive(Clone, Copy)]
struct Arrival {
    x: f64,
    opacity: f64,
}

/// Номер шага и переходы между шагами.
#[derive(Clone, Copy)]
struct Steps {
    step: RwSignal<usize>,
    stage: NodeRef<Div>,
    /// Задан только после перехода: при открытии мастера первый шаг стоит на месте.
    arrival: StoredValue<Option<Arrival>>,
}

impl Steps {
    fn go(self, to: usize) {
        let Some(from) = self.step.try_get_untracked().filter(|&from| from != to) else { return };
        let dir = if to > from { 1.0 } else { -1.0 };
        let mut arrival = Arrival { x: SHIFT * dir, opacity: 0.0 };
        if let Some(stage) = self.stage.get_untracked() {
            if let Some(old) = find(&stage, ".setup-slide:not([inert])") {
                leave(&old, (-SHIFT * dir, 0.0), &Timing { duration: 140.0, easing: EASE_OUT, fill: "forwards" });
            }
            // разворот посреди движения: шаг, что ещё не успел уйти, возвращается из того, что сейчас видно
            if let Some(ghost) = find(&stage, &format!(".setup-slide[inert][data-step=\"{to}\"]")) {
                arrival = seen(&ghost, &stage);
                ghost.remove();
            }
        }
        self.arrival.set_value(Some(arrival));
        self.step.set(to);
    }

    /// «Продолжить» ждёт ответа программы. Если за это время нажали «Назад», вперёд уже не идём.
    fn next(self, from: usize) {
        if self.step.try_get_untracked() == Some(from) {
            self.go(from + 1);
        }
    }

    /// Фокус на заголовок шага.
    fn aim(self, step: usize, frames_left: u32) {
        if self.step.try_get_untracked() != Some(step) {
            return;
        }
        let Some(stage) = self.stage.try_get_untracked().flatten() else { return };
        match find(&stage, &format!(".setup-slide[data-step=\"{step}\"]:not([inert]) h1")) {
            Some(target) => {
                let options = FocusOptions::new();
                options.set_prevent_scroll(true);
                let _ = target.unchecked_into::<HtmlElement>().focus_with_options(&options);
            }
            None if frames_left > 0 => request_animation_frame(move || self.aim(step, frames_left - 1)),
            None => {}
        }
    }
}

fn find(stage: &Element, selector: &str) -> Option<Element> {
    stage.query_selector(selector).ok().flatten()
}

/// Где и насколько проявлен уходящий шаг.
fn seen(ghost: &Element, stage: &Element) -> Arrival {
    let style = window().get_computed_style(ghost).ok().flatten();
    let opacity = style.and_then(|s| s.get_property_value("opacity").ok()).and_then(|v| v.parse().ok()).unwrap_or(0.0);
    Arrival { x: ghost.get_bounding_client_rect().x() - stage.get_bounding_client_rect().x(), opacity }
}

fn arrive(slide: &Element, from: Arrival) {
    let mut start: Frame = vec![("opacity", from.opacity.into())];
    let mut end: Frame = vec![("opacity", 1.into())];
    if !reduced_motion() {
        start.push(("transform", format!("translateX({}px)", from.x).into()));
        end.push(("transform", "translateX(0px)".into()));
    }
    animate(slide, [start, end], &Timing::out(220.0));
}

/// Кусок пути между соседними шагами, в поле 272×608.
const CLIMB: [&str; LAST] = ["M20 496C20 386 76 386 76 276", "M76 276C76 166 132 166 132 56"];
/// Где стоят кружки шагов: левый верхний угол.
const PLACES: [(&str, &str); STEPS.len()] = [
    ("0px", "calc(81.58% - 20px)"),
    ("calc(27.94% - 20px)", "calc(45.39% - 20px)"),
    ("calc(48.53% - 20px)", "calc(9.21% - 20px)"),
];

/// Три шага на одной поднимающейся линии: пройденные нажимаются, чтобы вернуться.
#[component]
fn Climb(steps: Steps, finished: Memo<bool>) -> impl IntoView {
    let step = steps.step;
    let lines = move || CLIMB.iter().take(step.get()).map(|d| view! { <path class="cs" d=*d /><path class="fg" d=*d /> }).collect_view();
    let items = STEPS.iter().zip(PLACES).enumerate().map(|(i, (name, (left, top)))| {
        let done = Memo::new(move |_| i < step.get() || finished.get());
        view! {
            <li class:done=move || done.get() class:cur=move || { i == step.get() && !finished.get() } style:left=left style:top=top
                aria-current=move || (i == step.get()).then_some("step")>
                <button type="button" disabled=move || { i >= step.get() } on:click=move |_| steps.go(i)>
                    <b>{move || if done.get() { view! { <Ico icon=Icon::CHECK /> }.into_any() } else { (i + 1).into_any() }}</b>
                    {*name}
                </button>
            </li>
        }
    });
    view! {
        <nav class="climb" aria-label="Шаги настройки">
            <svg viewBox="0 0 272 608" preserveAspectRatio="none" aria-hidden="true">{CLIMB.map(|d| view! { <path class="bg" d=d /> })}{lines}</svg>
            <ol>{items.collect_view()}</ol>
        </nav>
    }
}

#[component]
fn Slide(step: usize, steps: Steps, forward: [Callback<()>; LAST], skip: Memo<&'static str>, on_close: Callback<()>) -> impl IntoView {
    let node = NodeRef::<Div>::new();
    node.on_load(move |slide| {
        if let Some(arrival) = steps.arrival.try_get_value().flatten() {
            arrive(&slide, arrival);
        }
    });
    let back = Callback::new(move |()| steps.go(step.saturating_sub(1)));
    let body = match step {
        0 => view! { <ProxyStep next=forward[0] skip=skip on_close=on_close /> }.into_any(),
        1 => view! { <AppsStep next=forward[1] back=back /> }.into_any(),
        _ => view! {
            <PowerStep back=back fix=Callback::new(move |()| steps.go(0)) done=on_close />
        }
        .into_any(),
    };
    view! { <div class="setup-slide" data-step=step.to_string() node_ref=node>{body}</div> }
}

#[component]
pub fn Setup(on_close: Callback<()>) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    // загружаем заранее, чтобы галочки на втором шаге не менялись на глазах
    store.native.icons();
    store.native.installed();

    let steps = Steps { step: RwSignal::new(0), stage: NodeRef::new(), arrival: StoredValue::new(None) };
    let step = steps.step;
    // переходы вперёд живут дольше шага: ответ программы может прийти, когда шаг уже сменился
    let forward = [0, 1].map(|from| Callback::new(move |()| steps.next(from)));
    let on = st.pick(|s| s.on);
    let online = st.pick(|s| s.link.phase == LinkPhase::Online);
    let skip = st.pick(|s| if s.setup_done { "Закрыть настройку" } else { "Пропустить настройку" });
    let last = Memo::new(move |_| step.get() == LAST);
    let finished = Memo::new(move |_| last.get() && on.get() && online.get());

    // при открытии мастера фокус не трогаем
    Effect::new(move |previous: Option<usize>| {
        let now = step.get();
        if previous.is_some_and(|previous| previous != now) {
            // после кадра: поле нового шага не должно перехватить фокус у заголовка
            request_animation_frame(move || steps.aim(now, AIM_FRAMES));
        }
        now
    });

    view! {
        <main class="setup">
            <Climb steps=steps finished=finished />
            <div class="setup-stage" node_ref=steps.stage>
                <For each=move || [step.get()] key=|step| *step let:shown>
                    <Slide step=shown steps=steps forward=forward skip=skip on_close=on_close />
                </For>
            </div>
        </main>
    }
}
