use crate::components::button::{Button, Variant};
use crate::components::panel::Panel;
use crate::components::proxy_draft::use_proxy_draft;
use crate::components::proxy_fields::ProxyFields;
use crate::ipc::api;
use crate::store::Store;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[component]
pub fn AddProxyForm(#[prop(optional)] auto_focus: bool) -> impl IntoView {
    let store = Store::get();
    let draft = use_proxy_draft();
    let name = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let add = move |e: SubmitEvent| {
        e.prevent_default();
        if !draft.ok.get_untracked() || busy.get_untracked() {
            return;
        }
        busy.set(true);
        let (raw, name_typed) = (draft.raw.get_untracked(), name.get_untracked());
        spawn_local(async move {
            if store.run(api::add_proxy(raw, name_typed)).await.is_some() {
                draft.reset();
                name.try_set(String::new());
                store.toasts.ok("Прокси добавлен");
            }
            busy.try_set(false);
        });
    };

    view! {
        <Panel pad=true>
            <form on:submit=add>
                <ProxyFields draft=draft auto_focus=auto_focus />
                <div class="addrow">
                    <label class="field grow">
                        <span>"Название, если нужно"</span>
                        <input class="input" prop:value=move || name.get() on:input=move |e| name.set(event_target_value(&e))
                            placeholder="Например, Германия" />
                    </label>
                    <Button kind="submit" variant=Variant::Primary busy=busy disabled=Signal::derive(move || !draft.ok.get())>"Добавить"</Button>
                </div>
            </form>
        </Panel>
    }
}
