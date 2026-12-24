//! Выбор прокси прямо на месте: активный с флагом на кнопке, остальные в меню с задержкой последней проверки.

use super::flag::Flag;
use super::ico::{Ico, Icon};
use super::menu::Menu;
use crate::ipc::api;
use crate::store::{Ping, St, Store};
use leptos::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Флаг и название активного прокси.
    Active,
    /// «Другой прокси»: активный не работает, его в списке нет.
    Other,
}

#[component]
pub fn ProxyPick(
    #[prop(into)] face: Signal<Face>,
    /// Главная кнопка ответа.
    #[prop(optional, into)]
    primary: Signal<bool>,
    /// Последним пунктом «Добавить прокси»; без него пункта нет.
    #[prop(optional, into)]
    on_add: Option<Callback<()>>,
) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let active = st.pick(|s| s.proxies.iter().find(|p| p.active).map(|p| (p.id.clone(), p.name.clone())).unwrap_or_default());
    let choices = Memo::new(move |_| {
        let all = face.get() == Face::Active;
        st.with(|s| s.proxies.iter().filter(|p| all || !p.active).map(|p| (p.id.clone(), p.name.clone(), p.active)).collect::<Vec<_>>())
    });
    let any = Memo::new(move |_| choices.with(|c| !c.is_empty()));
    let country = Signal::derive(move || active.with(|(id, _)| store.countries.of(id)).unwrap_or_default());
    let on_button = move || match face.get() {
        Face::Active => view! { <Flag code=country size=20 /><span class="clip">{move || active.with(|a| a.1.clone())}</span><Ico icon=Icon::DOWN class="small" /> }.into_any(),
        Face::Other => view! { "Другой прокси"<Ico icon=Icon::DOWN class="small" /> }.into_any(),
    };
    let name = Signal::derive(move || (face.get() == Face::Active).then(|| format!("Прокси: {}", active.with(|a| a.1.clone()))));
    let option = move |(id, name, chosen): (String, String, bool)| {
        let code = store.countries.of(&id).unwrap_or_default();
        let ms = match store.pings.of(&id) {
            Some(Ping::Ok(ms)) => Some(view! { <span class="muted">{ms}" мс"</span> }.into_any()),
            Some(Ping::Failed(_)) => Some(view! { <span class="bad">"Не отвечает"</span> }.into_any()),
            _ => None,
        };
        let pick = move |_| if !chosen { store.start(api::set_active(id.clone())) };
        view! {
            <button type="button" role="option" aria-selected=chosen.to_string() on:click=pick>
                <Flag code=code size=24 />
                <span class="grow clip">{name}</span>
                {ms}
                {chosen.then(|| view! { <Ico icon=Icon::CHECK class="small" /> })}
            </button>
        }
    };
    view! {
        // выбирать не из чего и добавлять негде: кнопка вела бы в пустое меню
        <Show when=move || any.get() || on_add.is_some()>
            <Menu label="Выбрать прокси" role="listbox" class=Signal::derive(move || if primary.get() { "btn pick primary" } else { "btn pick" }.to_string())
                name=name face=on_button>
                {move || choices.get().into_iter().map(option).collect_view()}
                {on_add.map(|add| view! {
                    {any.get().then(|| view! { <hr /> })}
                    <button type="button" role="option" aria-selected="false" on:click=move |_| add.run(())><Ico icon=Icon::PLUS />"Добавить прокси"</button>
                })}
            </Menu>
        </Show>
    }
}
