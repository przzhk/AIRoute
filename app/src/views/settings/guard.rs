//! Защита от утечки, заморозка и то, как часто проверять прокси.

use crate::components::number_field::NumberField;
use crate::components::panel::Panel;
use crate::components::row::Row;
use crate::components::seg::Seg;
use crate::components::switch::Switch;
use crate::store::{St, Store};
use airoute_contract::OptionName;
use leptos::prelude::*;

const EVERY: [(u32, &str); 6] = [(0, "Выкл"), (3, "3 мин"), (5, "5 мин"), (10, "10 мин"), (30, "30 мин"), (60, "1 час")];

/// Готовые промежутки и своё значение: от минуты до суток.
#[component]
fn CheckEvery() -> impl IntoView {
    let store = Store::get();
    let minutes = St::get().pick(|s| s.auto_check_min);
    let own = Memo::new(move |_| Some(minutes.get()).filter(|minutes| EVERY.iter().all(|(preset, _)| preset != minutes)));
    let choose = move |value: u32| store.set_option(OptionName::AutoCheckMin, value);
    view! {
        <div class="row every">
            <div class="grow">
                <span class="t">"Как часто проверять прокси"</span>
                <span class="d">"Связь и страну выхода. После смены сети или сна проверка идёт всегда."</span>
            </div>
            <div class="every-pick">
                <Seg label="Как часто проверять прокси" value=minutes options=EVERY on_change=choose />
                <NumberField label="Свой промежуток в минутах" value=own min=1 max=1440 suffix="мин" placeholder="своё"
                    invalid_text="Введите число от 1 до 1440." on_commit=choose />
            </div>
        </div>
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
    view! {
        <Panel>
            <Row title="Защита от утечки"
                desc=move || view! {
                    "Пока прокси не работает или выходит в закрытой стране, сервисы ИИ не выходят в сеть через ваш обычный адрес."
                    <Show when=move || unprotected.get()>
                        <span class="warn">" Сейчас выключена: при обрыве связи они могут пойти напрямую."</span>
                    </Show>
                }>
                <Switch label="Защита от утечки" on=protect on_change=move |v| store.set_option(OptionName::Protect, v) />
            </Row>
            <Row title="Замораживать программы без связи"
                desc=move || view! {
                    "Claude, ChatGPT и другие программы ИИ замирают и продолжают с того же места, когда прокси вернётся. Браузеры не трогаются."
                    {move || unprotected.get().then_some(" Работает только вместе с защитой.")}
                }>
                <Switch label="Замораживать программы без связи" on=freeze disabled=unprotected
                    on_change=move |v| store.set_option(OptionName::Freeze, v) />
            </Row>
            <CheckEvery />
        </Panel>
    }
}
