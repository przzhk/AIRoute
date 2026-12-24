use super::screen::{heading, Screen};
use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::components::panel::Panel;
use crate::components::proxy_draft::use_proxy_draft;
use crate::components::proxy_fields::ProxyFields;
use crate::ipc::api;
use crate::kit::format::capitalize;
use crate::store::{St, Store};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Причина отказа для человека: с заглавной буквы и без служебного кода Windows.
fn reason(error: &str) -> String {
    let mut text = error.to_string();
    while let Some(start) = text.find("(os error ") {
        let Some(length) = text[start..].find(')') else { break };
        let before = text[..start].trim_end().len();
        text.replace_range(before..start + length + 1, "");
    }
    capitalize(&format!("{}.", text.trim().trim_end_matches('.')))
}

/// Добавляет прокси из черновика или исправляет добавленный раньше (`mine`) и делает его активным.
async fn save_draft(st: St, store: Store, raw: String, mine: RwSignal<Option<String>>) -> Result<Option<String>, String> {
    let old: Vec<String> = st.now().proxies.iter().map(|p| p.id.clone()).collect();
    let known = mine.try_get_untracked().flatten().filter(|id| old.contains(id));
    let applied = match &known {
        Some(id) => api::update_proxy(id.clone(), raw, String::new()).await?,
        None => api::add_proxy(raw, String::new()).await?,
    };
    let id = known.or_else(|| applied.state.proxies.iter().find(|p| !old.contains(&p.id)).map(|p| p.id.clone()));
    mine.try_set(id.clone());
    let active = applied.state.active.clone();
    store.app.publish(applied.state);
    if let Some(id) = id.as_ref().filter(|&id| active.as_ref() != Some(id)) {
        store.app.publish(api::set_active(id.clone()).await?.state);
    }
    Ok(id)
}

#[component]
fn SavedProxies(on_pick: Callback<String>) -> impl IntoView {
    let st = St::get();
    let proxies = st.pick(|s| s.proxies.clone());
    // отметка меняется только вслед за состоянием программы: после нажатия вернуть её на место
    let restore = Trigger::new();
    view! {
        <Panel>
            <For each=move || proxies.get() key=|p| p.id.clone() let:proxy>
                {
                    let id = StoredValue::new(proxy.id);
                    let saved = Memo::new(move |_| proxies.with(|all| id.with_value(|id| all.iter().find(|p| p.id == *id).cloned())));
                    let active = move || {
                        restore.track();
                        saved.with(|p| p.as_ref().is_some_and(|p| p.active))
                    };
                    let name = move || saved.with(|p| p.as_ref().map(|p| p.name.clone()));
                    let display = move || saved.with(|p| p.as_ref().map(|p| p.display.clone()));
                    view! {
                        <label class="row pick">
                            <input type="radio" name="proxy" prop:checked=active on:change=move |_| {
                                restore.notify();
                                on_pick.run(id.get_value());
                            } />
                            <span class="grow">
                                <span class="t clip">{name}</span>
                                <span class="d mono clip">{display}</span>
                            </span>
                        </label>
                    }
                }
            </For>
        </Panel>
    }
}

#[component]
pub fn ProxyStep(next: Callback<()>) -> impl IntoView {
    let st = St::get();
    let store = Store::get();
    let draft = use_proxy_draft();
    let some = st.pick(|s| !s.proxies.is_empty());
    let adding = RwSignal::new(!some.get_untracked());
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    // прокси, добавленный на этом шаге: повторная попытка исправляет его, а не создаёт второй
    let mine = RwSignal::new(None::<String>);
    Effect::new(move |_| {
        draft.raw.with(|_| ());
        error.set(None);
    });
    let incomplete = Memo::new(move |_| adding.get() && !draft.ok.get());

    let submit = move |()| {
        if busy.get_untracked() || incomplete.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        let (new, raw) = (adding.get_untracked(), draft.raw.get_untracked());
        spawn_local(async move {
            let checked = async {
                let id = if new {
                    save_draft(st, store, raw, mine).await?
                } else {
                    st.now().proxies.iter().find(|p| p.active).map(|p| p.id.clone())
                };
                if let Some(id) = id {
                    api::ping(id).await?;
                }
                Ok::<_, String>(())
            };
            match checked.await {
                Ok(()) => {
                    next.try_run(());
                }
                Err(e) => {
                    error.try_set(Some(e));
                }
            }
            busy.try_set(false);
        });
    };
    let pick = Callback::new(move |id| {
        error.set(None);
        store.start(api::set_active(id));
    });
    let switch_mode = move |_| {
        error.set(None);
        adding.update(|adding| *adding = !*adding);
    };

    let hero = move || {
        heading(
            Signal::derive(move || if adding.get() { "Вставьте данные прокси" } else { "Через какой прокси идти" }),
            Signal::derive(move || {
                if adding.get() {
                    "Скопируйте их из письма или личного кабинета сервиса, где вы взяли прокси. Можно вставить строку целиком."
                } else {
                    "Выберите один из сохранённых или добавьте новый."
                }
            }),
        )
    };
    let failed = Memo::new(move |_| error.with(Option::is_some));
    let actions = move || {
        view! {
            <Show when=move || failed.get()>
                <Button variant=Variant::Ghost on:click=move |_| { next.try_run(()); }>"Продолжить без проверки"</Button>
            </Show>
            <Button kind="submit" variant=Variant::Primary busy=busy disabled=incomplete>
                {move || if failed.get() { "Проверить ещё раз" } else { "Проверить и продолжить" }}
            </Button>
        }
    };

    view! {
        <Screen hero=hero actions=actions on_submit=submit>
            <Show when=move || adding.get() fallback=move || view! { <SavedProxies on_pick=pick /> }>
                <Panel pad=true>
                    <ProxyFields draft=draft auto_focus=true />
                </Panel>
            </Show>
            <Show when=move || some.get() && mine.with(Option::is_none)>
                <button type="button" class="link" on:click=switch_mode>
                    {move || if adding.get() { "Выбрать из сохранённых" } else { "Добавить другой прокси" }}
                </button>
            </Show>
            <Show when=move || busy.get()>
                <p class="hint" role="status">"Проверяю связь с прокси…"</p>
            </Show>
            {move || error.get().map(|e| view! {
                <div class="callout" role="alert">
                    <Ico icon=Icon::ALERT />
                    <span><b>"Прокси не отвечает."</b> " " {reason(&e)} " Проверьте адрес, логин и пароль."</span>
                </div>
            })}
        </Screen>
    }
}

#[cfg(test)]
mod tests {
    use super::reason;

    #[test]
    fn refusal_reads_as_a_sentence_without_the_windows_code() {
        assert_eq!(reason("прокси не отвечает (os error 10060)"), "Прокси не отвечает.");
        assert_eq!(reason("нет ответа (os error 10061): связь закрыта.."), "Нет ответа: связь закрыта.");
        assert_eq!(reason("таймаут"), "Таймаут.");
    }
}
