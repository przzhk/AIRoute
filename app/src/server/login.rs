//! Вход на сервер: адрес, имя и пароль; порт и ключ — на шаг в стороне.

use super::paste::{take_apart, Taken};
use crate::components::button::Button;
use crate::components::ico::{Ico, Icon};
use crate::components::proxy_fields::focused;
use crate::ipc::host;
use crate::store::{Fields, Removal, Store};
use leptos::ev::ClipboardEvent;
use leptos::html::Input;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Разложить взятое по полям; названия того, что взяли.
fn put(fields: Fields, taken: Taken) -> Vec<&'static str> {
    let mut named = vec![];
    let mut set = |name, field: RwSignal<String>, value: Option<String>| {
        if let Some(value) = value {
            field.set(value);
            named.push(name);
        }
    };
    set("адрес", fields.host, taken.host);
    set("порт", fields.port, taken.port.map(|port| port.to_string()));
    set("имя", fields.user, taken.user);
    set("пароль", fields.password, taken.password);
    named
}

/// Адрес, набранный как `root@203.0.113.5:2222`, раскладывается по полям.
pub fn settle(fields: Fields) {
    let typed = fields.host.get_untracked();
    let taken = take_apart(&typed);
    if taken.host.as_deref().is_some_and(|host| host != typed) {
        put(fields, taken);
    }
}

/// Вставленное целиком: письмо или строка не только с адресом. Что об этом сказать; None — вставить как обычно.
fn paste(fields: Fields, text: &str) -> Option<String> {
    let taken = take_apart(text);
    let more = taken.port.is_some() || taken.user.is_some() || taken.password.is_some();
    if !more && !text.trim().contains('\n') {
        return None;
    }
    let named = put(fields, taken);
    Some(match named.split_last() {
        None => "Не получилось разобрать: впишите адрес, имя и пароль по отдельности".into(),
        Some((last, [])) => format!("Взят {last}."),
        Some((last, rest)) => format!("Взяты {} и {last}.", rest.join(", ")),
    })
}

/// Поле секрета: скрыто, пока не попросят показать. Менеджеры паролей и подстановка его не трогают.
#[component]
pub fn Secret(
    id: &'static str,
    label: &'static str,
    value: RwSignal<String>,
    shown: RwSignal<bool>,
    #[prop(optional)] node: NodeRef<Input>,
    /// id пояснения, которое читается вместе с полем.
    #[prop(optional)]
    described: Option<&'static str>,
) -> impl IntoView {
    view! {
        <div class="lbl">
            <label for=id>{label}</label>
            <span class="field srv-secret">
                <input class="mono" id=id node_ref=node type=move || if shown.get() { "text" } else { "password" }
                    prop:value=move || value.get() on:input=move |e| value.set(event_target_value(&e)) aria-describedby=described
                    autocomplete="new-password" autocapitalize="off" spellcheck="false" />
                <button type="button" class="ib" aria-label="Показать пароль" title="Показать пароль" aria-pressed=move || shown.get().to_string()
                    on:click=move |_| shown.update(|shown| *shown = !*shown)>
                    <Ico icon=Signal::derive(move || if shown.get() { Icon::EYE_OFF } else { Icon::EYE }) />
                </button>
            </span>
        </div>
    }
}

/// Что и откуда уберут.
fn what(removal: Removal) -> impl IntoView {
    let names = removal.names.iter().map(|name| format!("«{name}»")).collect::<Vec<_>>().join(" и ");
    view! {
        <p class="srv-what">
            "Сервер "<span class="mono">{removal.server.host}</span>
            {(!names.is_empty()).then(|| format!(". Из списка пропадут {names}"))}
        </p>
    }
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).into()
}

#[component]
pub fn LoginForm() -> impl IntoView {
    let server = Store::get().server;
    let fields = server.fields;
    let removal = server.removal.get_untracked();
    let removing = removal.is_some();
    let shown = RwSignal::new(false);
    let note = RwSignal::new(None::<String>);
    let toasts = Store::get().toasts;
    // при первом заходе пишут адрес, после неудачи и при уборке — пароль
    let (mut address, mut password) = (NodeRef::new(), NodeRef::new());
    if removing || server.error.with_untracked(Option::is_some) {
        password = focused();
    } else {
        address = focused();
    }
    let pasted = move |e: ClipboardEvent| {
        let Some(text) = e.clipboard_data().and_then(|data| data.get_data("text").ok()) else { return };
        let said = paste(fields, &text);
        if said.is_some() {
            e.prevent_default();
        }
        note.set(said);
    };
    let choose = move |_| {
        spawn_local(async move {
            match host::open_file().await {
                Ok(Some(path)) => fields.key.set(Some(path)),
                Ok(None) => {}
                Err(e) => toasts.error(e),
            }
        });
    };
    let by_key = Memo::new(move |_| fields.key.with(Option::is_some));
    let aside = by_key.get_untracked() || fields.port.with_untracked(|port| !port.is_empty() && port != "22");
    view! {
        <div class="pf">
            {removal.map(what)}
            {(!removing).then(|| view! {
                <label class="lbl">
                    "Адрес сервера"
                    <span class="field big">
                        <input class="mono" node_ref=address prop:value=move || fields.host.get() on:input=move |e| fields.host.set(event_target_value(&e))
                            on:change=move |_| settle(fields) on:paste=pasted placeholder="203.0.113.5 или письмо хостинга целиком"
                            autocomplete="off" autocapitalize="off" spellcheck="false" />
                    </span>
                </label>
            })}
            <div class="pf-pair srv-login">
                <label class="lbl">
                    "Имя пользователя"
                    <span class="field">
                        <input class="mono" prop:value=move || fields.user.get() on:input=move |e| fields.user.set(event_target_value(&e))
                            autocomplete="off" autocapitalize="off" spellcheck="false" />
                    </span>
                </label>
                <Show when=move || by_key.get() fallback=move || view! { <Secret id="srv-password" label="Пароль" value=fields.password shown=shown node=password /> }>
                    <div class="lbl">
                        <span>"Файл ключа"</span>
                        <span class="field srv-secret">
                            <span class="mono clip" title=move || fields.key.get()>{move || fields.key.with(|key| key.as_deref().map(file_name))}</span>
                            <button type="button" class="ib" aria-label="Убрать файл ключа и войти по паролю" title="Войти по паролю"
                                on:click=move |_| fields.key.set(None)><Ico icon=Icon::X /></button>
                        </span>
                    </div>
                </Show>
            </div>
            <p class="pf-note" role="status">
                {move || note.get()}" "{move || if by_key.get() { "Файл ключа программа не копирует" } else { "Пароль программа не сохраняет" }}
            </p>
            <details class="srv-more" open=aside>
                <summary>"Порт и вход по ключу"<Ico icon=Icon::DOWN /></summary>
                <div class="srv-aside">
                    <label class="lbl">
                        "Порт SSH"
                        <span class="field">
                            <input class="mono" inputmode="numeric" prop:value=move || fields.port.get() on:input=move |e| fields.port.set(event_target_value(&e))
                                placeholder="22" autocomplete="off" />
                        </span>
                    </label>
                    <Button on:click=choose>{move || if by_key.get() { "Выбрать другой файл" } else { "Выбрать файл ключа" }}</Button>
                </div>
            </details>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn a_key_is_named_by_its_file() {
        assert_eq!(file_name(r"C:\Users\me\.ssh\id_ed25519"), "id_ed25519");
        assert_eq!(file_name("key.pem"), "key.pem");
    }
}
