//! Настройки, которые есть и в мастере первой настройки, и на вкладке «Настройки». Порядок строк там разный.

use super::row::Row;
use super::seg::Seg;
use super::switch::Switch;
use crate::store::Store;
use airoute_contract::{OptionName, Theme};
use leptos::prelude::*;

#[component]
pub fn AutostartRow(#[prop(into)] on: Signal<bool>) -> impl IntoView {
    let store = Store::get();
    view! {
        <Row title="Запускать вместе с Windows" desc="Откроется в трее, без окна">
            <Switch label="Запускать вместе с Windows" on=on on_change=move |v| store.set_option(OptionName::Autostart, v) />
        </Row>
    }
}

#[component]
pub fn NotifyRow(#[prop(into)] on: Signal<bool>) -> impl IntoView {
    let store = Store::get();
    view! {
        <Row title="Уведомления" desc="Когда прокси пропал, вернулся или сменилась страна">
            <Switch label="Уведомления" on=on on_change=move |v| store.set_option(OptionName::Notify, v) />
        </Row>
    }
}

#[component]
pub fn ThemeRow(#[prop(into)] theme: Signal<Theme>) -> impl IntoView {
    let store = Store::get();
    // программе нужно то же имя темы, что и в договоре
    let choose = move |v: Theme| store.set_option(OptionName::Theme, serde_wasm_bindgen::to_value(&v).unwrap_or_default());
    view! {
        <Row title="Тема">
            <Seg label="Тема" value=theme options=[(Theme::System, "Как в Windows"), (Theme::Light, "Светлая"), (Theme::Dark, "Тёмная")] on_change=choose />
        </Row>
    }
}
