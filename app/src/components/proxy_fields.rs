use super::ico::{Ico, Icon};
use super::proxy_draft::{ProxyDraft, ProxyParts};
use super::seg::Seg;
use leptos::html::Input;
use leptos::prelude::*;

/// Поле, в которое ввод переходит сразу, как оно появилось.
fn focused() -> NodeRef<Input> {
    let node = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if let Some(input) = node.get() {
            let _ = input.focus();
        }
    });
    node
}

/// Значение одной части и её правка.
fn part(
    draft: ProxyDraft,
    get: fn(&ProxyParts) -> &String,
    set: fn(&mut ProxyParts, String),
) -> (impl Fn() -> String, impl Fn(leptos::ev::Event)) {
    let value = move || draft.fields.with(|f| get(f).clone());
    let input = move |e| {
        let typed = event_target_value(&e);
        draft.fields.update(|f| set(f, typed));
    };
    (value, input)
}

#[component]
fn ManualFields(draft: ProxyDraft) -> impl IntoView {
    let first = focused();
    let (host, set_host) = part(draft, |f| &f.host, |f, v| f.host = v);
    let (port, set_port) = part(draft, |f| &f.port, |f, v| f.port = v);
    let (user, set_user) = part(draft, |f| &f.user, |f, v| f.user = v);
    let (pass, set_pass) = part(draft, |f| &f.pass, |f, v| f.pass = v);
    let scheme = Memo::new(move |_| draft.fields.with(|f| f.scheme));
    view! {
        <div class="pf-grid">
            <div class="field wide">
                <span>"Тип"</span>
                <Seg label="Тип прокси" value=scheme options=[("http", "HTTP"), ("https", "HTTPS"), ("socks5", "SOCKS5")]
                    on_change=move |scheme| draft.fields.update(|f| f.scheme = scheme) />
            </div>
            <label class="field host">
                <span>"Адрес"</span>
                <input class="input mono" node_ref=first prop:value=host on:input=set_host placeholder="203.0.113.10" spellcheck="false" />
            </label>
            <label class="field">
                <span>"Порт"</span>
                <input class="input mono" inputmode="numeric" prop:value=port on:input=set_port placeholder="8080" />
            </label>
            <label class="field half">
                <span>"Логин"</span>
                <input class="input mono" prop:value=user on:input=set_user autocomplete="off" spellcheck="false" />
            </label>
            <label class="field half">
                <span>"Пароль"</span>
                <input class="input mono" type="password" prop:value=pass on:input=set_pass autocomplete="off" />
            </label>
        </div>
    }
}

#[component]
fn LineField(draft: ProxyDraft, auto_focus: bool) -> impl IntoView {
    let node = if auto_focus { focused() } else { NodeRef::new() };
    view! {
        <label class="field">
            <span>"Строка прокси или ссылка vless://"</span>
            <input class="input mono" node_ref=node prop:value=move || draft.line.get() on:input=move |e| draft.line.set(event_target_value(&e))
                placeholder="203.0.113.10:8080:login:password" spellcheck="false" autocomplete="off" />
        </label>
    }
}

/// Что программа поняла из набранного, и переход к другому способу ввода.
#[component]
fn DraftNote(draft: ProxyDraft) -> impl IntoView {
    let class = move || draft.seen.with(|s| s.as_ref().map_or("", |s| if s.ok { "good" } else { "bad" }));
    let note = move || match draft.seen.get() {
        Some(seen) => view! { <Ico icon=if seen.ok { Icon::CHECK } else { Icon::ALERT } />{seen.text} }.into_any(),
        None if draft.manual.get() => "Логин и пароль нужны не всегда".into_any(),
        None => "Подойдут HTTP, HTTPS, SOCKS5 и VLESS".into_any(),
    };
    view! {
        <div class="pf-note">
            <span role="status" class=class>{note}</span>
            <button type="button" class="link" on:click=move |_| draft.manual.update(|m| *m = !*m)>
                {move || if draft.manual.get() { "Вставить одной строкой" } else { "Ввести по полям" }}
            </button>
        </div>
    }
}

/// Ввод прокси: одной строкой или по полям. auto_focus ставит курсор в строку.
#[component]
pub fn ProxyFields(draft: ProxyDraft, #[prop(optional)] auto_focus: bool) -> impl IntoView {
    view! {
        <div>
            <Show when=move || draft.manual.get() fallback=move || view! { <LineField draft=draft auto_focus=auto_focus /> }>
                <ManualFields draft=draft />
            </Show>
            <DraftNote draft=draft />
        </div>
    }
}
