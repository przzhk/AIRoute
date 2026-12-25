use super::button::Button;
use super::ico::{Ico, Icon};
use super::proxy_draft::{ProxyDraft, ProxyParts, Seen};
use super::seg::Seg;
use leptos::html::Input;
use leptos::prelude::*;

/// Поле, в которое ввод переходит сразу, как оно появилось.
pub fn focused() -> NodeRef<Input> {
    let node = NodeRef::<Input>::new();
    Effect::new(move |_| {
        // после кадра: лист, в котором стоит поле, сначала берёт фокус себе
        if let Some(input) = node.get() {
            request_animation_frame(move || drop(input.focus()));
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
        <Seg label="Тип прокси" value=scheme options=[("http", "HTTP"), ("https", "HTTPS"), ("socks5", "SOCKS5")]
            on_change=move |scheme| draft.fields.update(|f| f.scheme = scheme) />
        <div class="pf-pair addr">
            <label class="lbl">
                "Адрес"
                <span class="field"><input class="mono" node_ref=first prop:value=host on:input=set_host placeholder="203.0.113.10" spellcheck="false" /></span>
            </label>
            <label class="lbl">
                "Порт"
                <span class="field"><input class="mono" inputmode="numeric" prop:value=port on:input=set_port placeholder="8080" /></span>
            </label>
        </div>
        <div class="pf-pair">
            <label class="lbl">
                "Логин, если есть"
                <span class="field"><input class="mono" prop:value=user on:input=set_user autocomplete="off" spellcheck="false" /></span>
            </label>
            <label class="lbl">
                "Пароль"
                <span class="field"><input class="mono" type="password" prop:value=pass on:input=set_pass autocomplete="off" /></span>
            </label>
        </div>
    }
}

#[component]
fn LineField(draft: ProxyDraft, auto_focus: bool) -> impl IntoView {
    let node = if auto_focus { focused() } else { NodeRef::new() };
    let wrong = move || draft.seen.with(|s| matches!(s, Some(Err(_))));
    view! {
        <label class="lbl">
            "Строка прокси или ссылка vless://, hysteria2://"
            <span class="field big" class:error=wrong>
                <input class="mono" node_ref=node prop:value=move || draft.line.get() on:input=move |e| draft.line.set(event_target_value(&e))
                    aria-invalid=move || wrong().then_some("true") placeholder="203.0.113.10:8080:login:password" spellcheck="false" autocomplete="off" />
            </span>
        </label>
    }
}

/// Что программа поняла из набранного.
fn note(seen: Option<Seen>) -> impl IntoView {
    match seen {
        Some(Ok(parts)) => {
            let part = |(name, value): (&'static str, String)| view! { <dt>{name}</dt><dd class="mono">{value}</dd> };
            view! { <dl class="parsed">{parts.into_iter().map(part).collect_view()}</dl> }.into_any()
        }
        Some(Err(why)) => view! { <span class="pf-note bad"><Ico icon=Icon::ALERT />{why}</span> }.into_any(),
        None => view! { <span class="pf-note">"HTTP, HTTPS, SOCKS5, VLESS или Hysteria2"</span> }.into_any(),
    }
}

/// Ввод прокси: одной строкой или по полям. auto_focus ставит курсор в строку.
#[component]
pub fn ProxyFields(draft: ProxyDraft, #[prop(optional)] auto_focus: bool) -> impl IntoView {
    view! {
        <div class="pf">
            <Show when=move || draft.manual.get() fallback=move || view! { <LineField draft=draft auto_focus=auto_focus /> }>
                <ManualFields draft=draft />
            </Show>
            <div class="pf-seen" role="status">{move || note(draft.seen.get())}</div>
        </div>
    }
}

/// Переход к другому способу ввода там, где вкладкам не место.
#[component]
pub fn OtherWay(draft: ProxyDraft) -> impl IntoView {
    view! {
        <Button on:click=move |_| draft.manual.update(|m| *m = !*m)>
            {move || if draft.manual.get() { "Вставить строкой" } else { "Ввести по полям" }}
        </Button>
    }
}
