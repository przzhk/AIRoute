//! Главное окно: меню, рама с полосой и страницей, сообщения.

use super::rail::Rail;
use super::rail_state::use_rail;
use super::section::{use_section, Section};
use super::setup_wizard::{use_setup_wizard, SetupWizard};
use super::titlebar::Titlebar;
use super::Tab;
use crate::components::ico::{Ico, Icon};
use crate::components::toasts::Toasts;
use crate::kit::dom::follow_theme;
use crate::setup::Setup;
use crate::store::Store;
use crate::views::apps::Apps;
use crate::views::home::Home;
use crate::views::proxies::Proxies;
use crate::views::settings::Settings;
use leptos::prelude::*;

#[component]
fn Page(section: Section, wizard: SetupWizard) -> impl IntoView {
    let go = Callback::new(move |tab| section.go(tab, true));
    let open_setup = Callback::new(move |()| wizard.open());
    // перерисовывается только при смене раздела: состояние страницы и фокус живут, пока раздел тот же
    move || match section.tab.get() {
        Tab::Home => view! { <Home go=go open_setup=open_setup /> }.into_any(),
        Tab::Proxies => view! { <Proxies /> }.into_any(),
        Tab::Apps => view! { <Apps /> }.into_any(),
        Tab::Settings => view! { <Settings open_setup=open_setup /> }.into_any(),
    }
}

/// То, что в раме: мастер или страница. Показывается, когда состояние программы уже есть.
#[component]
fn Content(section: Section, wizard: SetupWizard) -> impl IntoView {
    Store::get().app.provide();
    let close_setup = Callback::new(move |()| {
        section.go(Tab::Home, false);
        wizard.close();
    });
    view! {
        <Show when=move || wizard.shown.get() fallback=move || view! { <Page section=section wizard=wizard /> }>
            <Setup on_close=close_setup />
        </Show>
    }
}

#[component]
pub fn App() -> impl IntoView {
    let store = Store::get();
    follow_theme(store.app.pick(|s| s.map(|s| s.theme).unwrap_or_default()));
    let updates = store.update.now();
    let update = Memo::new(move |_| updates.with(|u| u.found.as_ref().map(|release| release.version.clone())));
    let wizard = use_setup_wizard();
    let rail = use_rail();
    let loaded = store.app.loaded();
    let nav = Memo::new(move |_| loaded.get() && !wizard.shown.get());
    let section = use_section(rail.stage, nav);
    let relay_error = store.app.pick(|s| s.map(|s| s.relay_error.clone()).unwrap_or_default());
    let relay_text = move || relay_error.with(|e| e.strip_suffix('.').unwrap_or(e).to_string());

    view! {
        <div class="win" data-rail=move || {
            if !nav.get() {
                "none"
            } else if rail.open.get() {
                "open"
            } else {
                "closed"
            }
        }>
            <Show when=move || nav.get()>
                <Rail section=section rail=rail update=update />
            </Show>
            <div class="frame">
                <Titlebar in_setup=wizard.shown />
                <Show when=move || relay_error.with(|e| !e.is_empty())>
                    <div class="callout" role="alert"><Ico icon=Icon::ALERT />{relay_text}". Проверьте настройки сети."</div>
                </Show>
                <div class="stage" node_ref=rail.stage>
                    <Show when=move || loaded.get()>
                        <Content section=section wizard=wizard />
                    </Show>
                </div>
            </div>
            <Toasts />
        </div>
    }
}
