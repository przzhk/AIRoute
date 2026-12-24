use super::dests::Dest;
use crate::components::app_icon::AppIcon;
use crate::components::switch::Switch;
use crate::kit::routing::is_routed;
use crate::store::{St, Store};
use leptos::prelude::*;

/// Сервис, у которого своей программы нет: значок, название и переключатель.
#[component]
pub fn ServiceTile(service: Dest) -> impl IntoView {
    let store = Store::get();
    let Dest { option, id, name, domains, .. } = service;
    let rest = id == "other";
    let on = {
        let option = option.clone();
        St::get().pick(move |s| is_routed(s, &option))
    };
    view! {
        <div class="svc" title=domains.join(", ")>
            <AppIcon id=id />
            <Switch label=format!("{name} через прокси") on=on on_change=move |value| store.set_option(option.clone(), value) />
            // полное имя говорит переключатель, в плитку оно не помещается
            <span class="name">{if rest { "Другие ИИ".to_string() } else { name }}</span>
        </div>
    }
}
