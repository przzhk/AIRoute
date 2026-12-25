//! Репутация адреса выхода: строка на карточке работающего прокси и лист с подробностями.
//! Сама окно ничего не проверяет: спрашивают только кнопкой в листе.

use super::reputation_text::{activity, advice, answer, explain, list_credit, no_address, retry, service, summary, Tone};
use crate::components::button::{Button, Size, Variant};
use crate::components::copy::CopyButton;
use crate::components::ico::{Ico, Icon};
use crate::components::sheet::Sheet;
use crate::ipc::api;
use crate::kit::format::country_name;
use crate::kit::when::fmt_when;
use crate::store::{St, Store};
use airoute_contract::{exit_address, refused, CheckItem, RepPage, RepSource, Report, Status};
use leptos::ev::SubmitEvent;
use leptos::html::P;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Что окно знает об адресе работающего прокси.
#[derive(Clone, Copy)]
struct Exit {
    ip: Memo<Option<String>>,
    /// Только если он об этом самом адресе.
    report: Memo<Option<Report>>,
    checking: RwSignal<bool>,
    store: Store,
}

fn use_exit() -> Exit {
    let (st, store) = (St::get(), Store::get());
    let ip = st.pick(|s| exit_address(s.link.phase, &s.ip, &s.country).map(String::from));
    let report = Memo::new(move |_| store.reputation.known.with(|known| known.report.clone()).filter(|r| Some(&r.ip) == ip.get().as_ref()));
    Exit { ip, report, checking: store.reputation.checking, store }
}

/// «сегодня в 14:05»: когда спрашивали в последний раз.
fn asked(report: Option<&Report>) -> Option<i64> {
    report?.sources.iter().map(|s| s.asked).max()
}

fn mark(tone: Tone) -> impl IntoView {
    let (icon, class) = match tone {
        Tone::Good => (Icon::CHECK, "small good"),
        Tone::Warn => (Icon::ALERT, "small warn"),
        Tone::Unknown => (Icon::MINUS, "small muted"),
    };
    view! { <Ico icon=icon class=class /> }
}

/// Одна тихая строка на карточке: итог и когда. Открывает лист.
#[component]
pub fn ReputationLine(open: RwSignal<bool>) -> impl IntoView {
    let exit = use_exit();
    Effect::new(move |_| {
        exit.ip.track();
        exit.store.reputation.load();
    });
    let when = exit.store.clock.read(move || asked(exit.report.get().as_ref()).map(|at| fmt_when(at, js_sys::Date::now() as i64)));
    let line = move || {
        if exit.checking.get() {
            return ("проверяется…".into(), Tone::Unknown);
        }
        if exit.ip.with(Option::is_none) {
            return ("адрес выхода неизвестен".into(), Tone::Unknown);
        }
        let (text, tone) = summary(exit.report.get().as_ref());
        (when.get().map_or_else(|| text.clone(), |when| format!("{text} · {when}")), tone)
    };
    let text = Memo::new(move |_| format!("Репутация адреса: {}", line().0));
    view! {
        <button type="button" class="link rep-line" class:warn=move || line().1 == Tone::Warn aria-haspopup="dialog"
            title=move || text.get() on:click=move |_| open.set(true)>
            {move || (line().1 == Tone::Warn).then(|| mark(Tone::Warn))}
            <span class="clip">{move || text.get()}</span>
        </button>
    }
}

fn open_page(page: RepPage) {
    let store = Store::get();
    spawn_local(async move {
        if let Err(e) = api::open_reputation_page(page).await {
            store.toasts.error(e);
        }
    });
}

/// Кого спросят по кнопке: говорится до первой проверки.
#[component]
fn Recipients() -> impl IntoView {
    view! {
        <div class="rep-part">
            <p>"Адрес прокси получат только эти службы. Хост, логин и пароль прокси не получит никто."</p>
            <ul class="rep-who">
                <li><strong>"proxycheck.io"</strong>" — чей это адрес"</li>
                <li><strong>"StopForumSpam"</strong>" — жалобы на спам"</li>
                <li><strong>"DroneBL и SpamCop"</strong>" — списки блокировок, запрос идёт через dns.google"</li>
                <li><strong>"Anthropic, OpenAI и Google"</strong>" — пробный запрос без входа в аккаунт"</li>
            </ul>
            <p class="muted">"Список Spamhaus AIRoute скачивает и сверяет на этом компьютере."</p>
        </div>
    }
}

/// Все источники: сначала те, что предупреждают, с тем, что делать.
#[component]
fn Sources(report: Report) -> impl IntoView {
    let v6 = report.ip.contains(':');
    let mut order = RepSource::ALL.map(|source| (source, report.source(source)));
    order.sort_by_key(|(_, entry)| !entry.is_some_and(|e| e.finding.warns()));
    let any_link = order.iter().any(|(_, entry)| entry.is_some_and(|e| e.finding.warns()));
    let rows = order.map(|(source, entry)| {
        let (text, tone) = entry.map_or_else(|| ("Ещё не спрашивали".into(), Tone::Unknown), |e| answer(e, country_name));
        let seen = entry.and_then(|e| activity(&e.finding));
        // у ответа о сети тревогой выглядит только замеченное
        let alarm = tone == Tone::Warn && seen.is_none();
        let advice = entry.and_then(advice);
        let note = entry.and_then(|e| explain(&e.finding));
        let again = entry.and_then(|e| e.retry.as_ref()).map(retry);
        let credit = entry.and_then(|e| e.list_date).map(list_credit);
        view! {
            <li class=("unknown", tone == Tone::Unknown)>
                {mark(tone)}
                <strong>{source.name()}</strong>
                <div>
                    <p class=("warn", alarm)>{text}</p>
                    {note.map(|line| view! { <p class="muted fine">{line}</p> })}
                    {seen.map(|line| view! { <p class="warn">{line}</p> })}
                    {advice.map(|advice| view! {
                        <p>{advice.text}</p>
                        <button type="button" class="link" on:click=move |_| open_page(advice.page)>
                            {advice.link}<Ico icon=Icon::OPEN class="small" />
                        </button>
                    })}
                    {[again, credit].into_iter().flatten().map(|line| view! { <p class="muted fine">{line}</p> }).collect_view()}
                </div>
            </li>
        }
    });
    view! {
        <section class="rep-part" aria-label="Что говорят базы">
            <h3>"Что говорят базы"</h3>
            <ul class="rep-rows">{rows.into_iter().collect_view()}</ul>
            {any_link.then(|| view! {
                <p class="muted fine">"Страницы открывает браузер, возможно не через прокси. Если там спросят адрес, впишите адрес прокси."</p>
            })}
            {v6.then(|| view! { <p class="muted fine">"Для адресов IPv6 списки могут быть неполными: «не в списке» значит меньше, чем для IPv4."</p> })}
        </section>
    }
}

/// Только факты: своего мнения об адресах сервисы не публикуют.
#[component]
fn AiView(report: Option<Report>) -> impl IntoView {
    let st = St::get();
    let country = st.pick(|s| country_name(&s.country));
    let ai = report.and_then(|r| r.ai);
    let any = |test: fn(&CheckItem) -> bool| ai.as_ref().is_some_and(|ai| ai.items.iter().any(test));
    let (refusal, challenged) = (any(refused), any(|i| i.status == Status::Unknown));
    view! {
        <section class="rep-part" aria-label="Как адрес видят ИИ-сервисы">
            <h3>"Как адрес видят ИИ-сервисы"</h3>
            <p class="muted">"Своё мнение об адресах сервисы не публикуют. Видно только то, что снаружи."</p>
            <p>"Страна по Cloudflare перед Claude и ChatGPT: "<strong>{move || country.get()}</strong></p>
            {ai.map(|ai| view! {
                <ul class="rep-rows">
                    {ai.items.into_iter().map(|item| {
                        let (text, tone) = service(&item);
                        view! {
                            <li class=("unknown", tone == Tone::Unknown)>
                                {mark(tone)}
                                <strong>{item.name}</strong>
                                <p>{text}</p>
                            </li>
                        }
                    }).collect_view()}
                </ul>
                <p class="muted fine">"«Отвечает» значит только, что на запрос без входа сервис не отказал по стране."</p>
            })}
            {refusal.then(|| view! { <p>"Если сервис не пускает, попробуйте прокси в другой стране: у хостера или в настройках VPN."</p> })}
            {challenged.then(|| view! {
                <p class="muted fine">"Проверку, которую проходит только браузер, программа пройти не может. Это не значит, что адрес плохой."</p>
            })}
        </section>
    }
}

/// Необязательный ключ proxycheck.io. Целиком в окно он не возвращается.
#[component]
fn Key() -> impl IntoView {
    let store = Store::get();
    let tail = Memo::new(move |_| store.reputation.known.with(|k| k.key_tail.clone()));
    let typed = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let save = move |key: String| {
        busy.set(true);
        spawn_local(async move {
            if store.reputation.set_key(key).await {
                typed.try_set(String::new());
            }
            busy.try_set(false);
        });
    };
    let submit = move |e: SubmitEvent| {
        e.prevent_default();
        let key = typed.get_untracked();
        if !key.trim().is_empty() {
            save(key);
        }
    };
    view! {
        <section class="rep-part" aria-label="Ключ proxycheck.io">
            <h3>"Свой ключ proxycheck.io"</h3>
            <p class="muted">"Не обязателен. Без ключа служба отвечает на 100 запросов в сутки с одного адреса, с бесплатным ключом на 1000."</p>
            <Show when=move || tail.with(String::is_empty) fallback=move || view! {
                <div class="rep-key">
                    <p class="grow">"Ключ сохранён, оканчивается на "<code>{move || tail.get()}</code></p>
                    <Button size=Size::Small busy=busy on:click=move |_| save(String::new())>"Убрать"</Button>
                </div>
            }>
                <form class="rep-key" on:submit=submit>
                    <label class="field grow">
                        <input type="password" autocomplete="off" spellcheck="false" aria-label="Ключ proxycheck.io" placeholder="Ключ"
                            prop:value=move || typed.get() on:input=move |e| typed.set(event_target_value(&e)) />
                    </label>
                    <Button kind="submit" busy=busy disabled=Signal::derive(move || typed.with(|t| t.trim().is_empty()))>"Сохранить"</Button>
                </form>
                <button type="button" class="link" on:click=move |_| open_page(RepPage::ProxycheckKey)>"Где взять ключ"<Ico icon=Icon::OPEN class="small" /></button>
            </Show>
        </section>
    }
}

/// Итог, кнопка и всё найденное об известном адресе.
#[component]
fn Known(ip: String) -> impl IntoView {
    let exit = use_exit();
    let st = St::get();
    let country = st.pick(|s| country_name(&s.country));
    let clock = exit.store.clock;
    let when = clock.read(move || asked(exit.report.get().as_ref()).map(|at| fmt_when(at, js_sys::Date::now() as i64)));
    // сколько ждать до повтора; None — спросить можно уже сейчас
    let wait = clock.read(move || {
        let now = js_sys::Date::now() as i64;
        let left = exit.report.with(|r| r.as_ref().map_or(0, |r| r.again_at)) - now;
        match (left + 59_999) / 60_000 {
            ..=0 => None,
            1..=5 => Some(format!("Повторить можно через {} мин", (left + 59_999) / 60_000)),
            _ => Some(format!("Повторить можно {}", fmt_when(now + left, now))),
        }
    });
    let checked = Memo::new(move |_| exit.report.with(Option::is_some));
    let outcome = move || {
        if exit.checking.get() {
            return ("Проверяю, это занимает до 20 секунд".into(), Tone::Unknown);
        }
        let (text, tone) = summary(exit.report.get().as_ref());
        (crate::kit::format::capitalize(&text), tone)
    };
    let address = StoredValue::new(ip);
    // на время проверки и паузы кнопка недоступна, и фокус с неё пропадает: переносится на итог
    let sum = NodeRef::<P>::new();
    Effect::new(move |was: Option<bool>| {
        let checking = exit.checking.get();
        if was == Some(true) && !checking {
            let lost = document().active_element().is_none_or(|e| matches!(e.tag_name().as_str(), "BODY" | "DIALOG"));
            if let Some(sum) = sum.get_untracked().filter(|_| lost) {
                let _ = sum.focus();
            }
        }
        checking
    });
    view! {
        <div class="rep-part">
            <div class="rep-addr">
                <code>{address.get_value()}</code>
                <CopyButton text=Signal::derive(move || address.get_value()) label="Скопировать адрес" />
                <span class="muted">{move || country.get()}</span>
            </div>
            <p class="rep-sum" node_ref=sum tabindex="-1" role="status" class:warn=move || outcome().1 == Tone::Warn>{move || outcome().0}</p>
            <Show when=move || checked.get() && !exit.checking.get()>
                <p class="muted">{move || when.get().map(|when| format!("Спрашивали {when}"))}</p>
            </Show>
            <div class="rep-go">
                <Button variant=Signal::derive(move || if checked.get() { Variant::Default } else { Variant::Primary }) busy=exit.checking
                    disabled=Signal::derive(move || wait.with(Option::is_some)) on:click=move |_| exit.store.reputation.check()>
                    {move || if checked.get() { "Проверить снова" } else { "Проверить" }}
                </Button>
                <span class="muted">{move || wait.get()}</span>
            </div>
        </div>
        {move || match exit.report.get() {
            Some(report) => view! {
                <Sources report=report.clone() />
                <AiView report=Some(report) />
            }.into_any(),
            None => view! {
                <Recipients />
                <AiView report=None />
            }.into_any(),
        }}
    }
}

#[component]
fn Body() -> impl IntoView {
    let exit = use_exit();
    let phase = St::get().pick(|s| s.link.phase);
    view! {
        {move || match exit.ip.get() {
            Some(ip) => view! { <Known ip=ip /> }.into_any(),
            None => view! { <p>{move || no_address(phase.get())}</p> }.into_any(),
        }}
        <Key />
    }
}

#[component]
pub fn ReputationSheet(open: RwSignal<bool>) -> impl IntoView {
    view! {
        <Sheet open=open on_close=move |()| open.set(false) title="Репутация адреса" drawer=true>
            <Show when=move || open.get()>
                <div class="rep"><Body /></div>
            </Show>
        </Sheet>
    }
}
