//! Защита от утечки, заморозка и то, как часто проверять прокси.

use crate::components::ico::{Ico, Icon};
use crate::components::menu::Menu;
use crate::components::number_field::NumberField;
use crate::components::row::Row;
use crate::components::switch::Switch;
use crate::kit::format::capitalize;
use crate::kit::verdict::UNPROTECTED;
use crate::store::{St, Store};
use airoute_contract::OptionName;
use leptos::prelude::*;

const EVERY: [u32; 6] = [3, 5, 10, 30, 60, 0];

/// «каждые 10 минут», «раз в час», «только вручную».
fn every(minutes: u32) -> String {
    match minutes {
        0 => "только вручную".into(),
        1 => "каждую минуту".into(),
        60 => "раз в час".into(),
        3 => "каждые 3 минуты".into(),
        m if m % 10 == 1 && m % 100 != 11 => format!("каждую {m} минуту"),
        m if (2..=4).contains(&(m % 10)) && !(12..=14).contains(&(m % 100)) => format!("каждые {m} минуты"),
        m => format!("каждые {m} минут"),
    }
}

/// Готовые промежутки и своё значение: от минуты до суток.
#[component]
fn CheckEvery() -> impl IntoView {
    let store = Store::get();
    let minutes = St::get().pick(|s| s.auto_check_min);
    let typing = RwSignal::new(false);
    let choose = move |value: u32| {
        typing.set(false);
        store.set_option(OptionName::AutoCheckMin, value);
    };
    let option = move |value: u32| {
        view! {
            <button type="button" role="option" aria-selected=move || (minutes.get() == value).to_string() on:click=move |_| choose(value)>{every(value)}</button>
        }
    };
    view! {
        <Row title="Проверять прокси" info="Связь и страну выхода. После сна и смены сети проверка идёт всегда">
            <Show when=move || typing.get() fallback=move || view! {
                <Menu label="Как часто проверять прокси" role="listbox" class="sel" name=Signal::derive(move || Some(format!("Проверять прокси: {}", every(minutes.get()))))
                    face=move || view! { {move || every(minutes.get())}<Ico icon=Icon::DOWN class="small" /> }>
                    {EVERY.map(option).collect_view()}
                    <hr />
                    <button type="button" role="option" aria-selected="false" on:click=move |_| typing.set(true)>"Своё…"</button>
                </Menu>
            }>
                <NumberField label="Свой промежуток в минутах" value=Signal::derive(move || Some(minutes.get())) min=1 max=1440 suffix="мин"
                    invalid_text="Введите число от 1 до 1440" on_commit=choose />
                <button type="button" class="ib" title="Готовые промежутки" aria-label="Готовые промежутки" on:click=move |_| typing.set(false)><Ico icon=Icon::X /></button>
            </Show>
        </Row>
    }
}

#[component]
pub fn Guard() -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let protect = st.pick(|s| s.guard.protect);
    // без защиты замораживать нечего: переключатель показывает «выключено»
    let freeze = st.pick(|s| s.guard.protect && s.guard.freeze);
    let unprotected = Signal::derive(move || !protect.get());
    let warning = Signal::derive(move || unprotected.get().then(|| capitalize(UNPROTECTED)));
    let needs = Signal::derive(move || unprotected.get().then(|| "Работает вместе с защитой".to_string()));
    view! {
        <section class="list" aria-label="Защита и проверки">
            <Row title="Защита от утечки" info="Пока прокси не отвечает или вышел в закрытой стране, ИИ-сервисы не выходят в сеть с вашего адреса" note=warning warn=true>
                <Switch label="Защита от утечки" on=protect on_change=move |v| store.set_option(OptionName::Protect, v) />
            </Row>
            <Row title="Замораживать программы" note=needs
                info="При обрыве Claude, ChatGPT, Antigravity, Grok Build, Claude Code и Codex CLI замирают, а потом продолжают с того же места. Браузеры не трогаем">
                <Switch label="Замораживать программы" on=freeze disabled=unprotected on_change=move |v| store.set_option(OptionName::Freeze, v) />
            </Row>
            <CheckEvery />
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::every;

    #[test]
    fn how_often_in_words() {
        let words = [0, 1, 3, 10, 21, 60, 112, 1440].map(every);
        let expected = ["только вручную", "каждую минуту", "каждые 3 минуты", "каждые 10 минут", "каждую 21 минуту", "раз в час", "каждые 112 минут", "каждые 1440 минут"];
        assert_eq!(words, expected);
    }
}
