use super::dests::Dest;
use crate::components::app_icon::AppIcon;
use crate::components::ico::{Ico, Icon};
use crate::components::row::Row;
use crate::components::switch::Switch;
use crate::kit::format::fmt_bytes;
use crate::kit::verdict::{Tone, Verdict};
use crate::store::Store;
use leptos::children::ViewFn;
use leptos::prelude::*;

/// Что ещё стоит сказать в свёрнутой строке.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Plain(String),
    /// Неполадка.
    Bad(String),
}

impl Note {
    fn view(self) -> impl IntoView {
        let text = match self {
            Note::Plain(text) => text.into_any(),
            Note::Bad(text) => view! { <span class="bad">{text}</span> }.into_any(),
        };
        view! { <span>" · "{text}</span> }
    }
}

/// Строка списка: значок, название, куда идёт, сколько прошло и переключатель. Всё остальное внутри.
#[component]
pub fn DestRow(
    dest: Memo<Dest>,
    verdict: Memo<Verdict>,
    chosen: Memo<bool>,
    /// Сколько прошло с запуска AIRoute.
    bytes: Memo<u64>,
    #[prop(into)] icon: Signal<Option<String>>,
    size: f64,
    /// У сервисов пояснять нечего: None.
    note: Option<Memo<Vec<Note>>>,
    /// Программы нет на этом компьютере.
    #[prop(into)]
    absent: Signal<bool>,
    /// Раскрыта сразу: сюда пришли по станции со схемы.
    open: bool,
    children: ChildrenFn,
) -> impl IntoView {
    let store = Store::get();
    let (id, option) = dest.with_untracked(|d| (d.id.clone(), d.option.clone()));
    let name = Memo::new(move |_| dest.with(|d| d.name.clone()));
    let frozen = Memo::new(move |_| verdict.with(|v| v.tone == Tone::Frost));

    let lead = move || {
        view! {
            <span class=move || if absent.get() { "dest-ico absent" } else { "dest-ico" }>
                <AppIcon id=id.clone() icon=icon size=size />
                <Show when=move || frozen.get()>
                    <span class="frost-mark"><Ico icon=Icon::SNOW /></span>
                </Show>
            </span>
        }
    };
    let title = move || view! { <span class="clip" title=move || name.get()>{move || name.get()}</span> };
    let desc = move || {
        view! {
            <span class=move || format!("st st-{}", verdict.with(|v| v.tone.name()))>{move || verdict.with(|v| v.word)}</span>
            {move || verdict.with(|v| v.why.clone()).map(|why| view! { <span>", "{why}</span> })}
            {note.map(|note| view! { <span class="note">{move || note.get().into_iter().map(Note::view).collect_view()}</span> })}
        }
    };

    view! {
        <Row
            class=if open { "dest wanted" } else { "dest" }
            default_open=open
            lead=lead
            title=title
            desc=desc
            details=ViewFn::from(move || view! { <div class="dest-body">{children()}</div> })
        >
            <span class="dest-traffic" title="Трафик с запуска AIRoute">{move || Some(bytes.get()).filter(|b| *b > 0).map(fmt_bytes)}</span>
            <Switch
                label=Signal::derive(move || format!("{} через прокси", name.get()))
                on=chosen
                on_change=move |value| store.set_option(option.clone(), value)
            />
        </Row>
    }
}
