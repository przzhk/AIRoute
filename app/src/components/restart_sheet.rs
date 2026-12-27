//! «Перезапустить» закрывает программу, не дожидаясь её согласия: сначала спрашиваем.

use super::button::{Button, Variant};
use super::sheet::Sheet;
use leptos::prelude::*;

#[component]
pub fn RestartSheet(open: RwSignal<bool>, #[prop(into)] name: Signal<String>, #[prop(into)] on_confirm: Callback<()>) -> impl IntoView {
    view! {
        <Sheet open=open on_close=move |()| open.set(false) title=Signal::derive(move || format!("Перезапустить {}?", name.get()))>
            <p>"Несохранённый текст и запущенные в программе задачи могут потеряться."</p>
            <div class="btns end">
                <Button variant=Variant::Ghost on:click=move |_| open.set(false)>"Отмена"</Button>
                <Button variant=Variant::Primary on:click=move |_| {
                    open.set(false);
                    on_confirm.run(());
                }>"Перезапустить"</Button>
            </div>
        </Sheet>
    }
}
