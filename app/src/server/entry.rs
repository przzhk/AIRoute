//! Откуда настройка видна со страницы «Прокси»: пункт меню у прокси своего сервера и строка об идущей работе.

use crate::components::button::{Button, Size};
use crate::components::ico::{Ico, Icon};
use crate::store::{Removal, Screen, St, Store};
use leptos::prelude::*;

/// Пункт меню «Убрать с сервера»; у обычных прокси его нет.
#[component]
pub fn RemoveFromServer(id: StoredValue<String>) -> impl IntoView {
    let st = St::get();
    let setup = Store::get().server;
    let server = st.pick(move |s| id.with_value(|id| s.servers.iter().find(|server| server.proxies.contains(id)).cloned()));
    let remove = move |_| {
        let Some(server) = server.get_untracked() else { return };
        let state = st.now();
        let names = state.proxies.iter().filter(|p| server.proxies.contains(&p.id)).map(|p| p.name.clone()).collect();
        setup.remove_from(Removal { server, names });
    };
    view! {
        <Show when=move || server.with(Option::is_some)>
            <button type="button" role="menuitem" on:click=remove><Ico icon=Icon::SERVER />"Убрать с сервера"</button>
        </Show>
    }
}

/// Настройка, о которой ещё не всё: идёт, ждёт ответа или не удалась, пока человек был в другом месте.
#[component]
pub fn ServerPending() -> impl IntoView {
    let server = Store::get().server;
    let busy = Memo::new(move |_| server.screen.with(|screen| matches!(screen, Screen::Busy(_))));
    let failed = move || server.screen.with(|screen| *screen == Screen::Login) && server.error.with(Option::is_some);
    let what = move || match () {
        () if busy.get() => super::title(server),
        () if failed() => "Не получилось настроить сервер",
        () => "Настройка сервера ждёт вас",
    };
    view! {
        <Show when=move || server.pending() && !server.visible()>
            <div class="list srv-pending">
                <div class="row">
                    <span class="srv-mark">
                        {move || if busy.get() { view! { <Ico icon=Icon::WAIT class="spin" /> }.into_any() } else { view! { <Ico icon=Icon::SERVER /> }.into_any() }}
                    </span>
                    <div class="who">
                        <strong>{what}</strong>
                        <span class="mono muted clip">{move || server.fields.host.get()}</span>
                    </div>
                    <Button size=Size::Small on:click=move |_| server.shown.set(true)>"Открыть"</Button>
                </div>
            </div>
        </Show>
    }
}
