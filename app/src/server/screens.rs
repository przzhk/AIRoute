//! Экраны после входа: ход работы, план и всё, о чём программа переспрашивает.

use super::login::Secret;
use super::password;
use crate::components::button::Button;
use crate::components::copy::CopyButton;
use crate::components::flag::Flag;
use crate::components::ico::{Ico, Icon};
use crate::components::progress_line::ProgressLine;
use crate::components::proxy_fields::focused;
use crate::kit::format::country_name;
use crate::store::{ServerSetup, Store, Work};
use airoute_contract::{ServerPlan, ServerStep};
use leptos::prelude::*;

/// Шаги работы по порядку, как их называет программа.
fn steps(work: Work, undo: bool) -> &'static [(ServerStep, &'static str)] {
    use ServerStep::*;
    match work {
        Work::Connect => &[(Connect, "Подключаемся"), (Inspect, "Осматриваем сервер")],
        Work::Install => &[(Download, "Скачиваем прокси"), (Install, "Устанавливаем"), (Check, "Проверяем связь")],
        Work::Check => &[(Check, "Проверяем связь")],
        Work::Remove if undo => &[(Remove, "Убираем всё, что поставили")],
        Work::Remove => &[(Connect, "Подключаемся"), (Remove, "Удаляем прокси")],
    }
}

/// Номер идущего шага и список: пока программа молчит, идёт первый.
pub fn at(server: ServerSetup, work: Work) -> (usize, &'static [(ServerStep, &'static str)]) {
    let list = steps(work, server.removal.with(Option::is_none));
    let now = server.progress.get().map(|progress| progress.step);
    (list.iter().position(|(step, _)| Some(*step) == now).unwrap_or(0), list)
}

/// Линия пути: пройденное залито, под идущим шагом — ход.
#[component]
pub fn Trail(work: Work) -> impl IntoView {
    let server = Store::get().server;
    let list = Memo::new(move |_| at(server, work));
    let percent = Signal::derive(move || server.progress.get().and_then(|progress| progress.percent));
    let item = move |(i, &(_, name)): (usize, &(ServerStep, &'static str))| {
        let done = Memo::new(move |_| i < list.get().0);
        let current = Memo::new(move |_| i == list.get().0);
        view! {
            <li class:done=move || done.get() class:cur=move || current.get() aria-current=move || current.get().then_some("step")>
                <i>{move || done.get().then(|| view! { <Ico icon=Icon::CHECK class="small" /> })}</i>
                <span>{name}</span>
                <Show when=move || current.get()><ProgressLine percent=percent label=name /></Show>
            </li>
        }
    };
    let items = list.get_untracked().1.iter().enumerate().map(item).collect_view();
    view! {
        <ol class="trail">{items}</ol>
        <Show when=move || server.cancelling.get() && work == Work::Install>
            <p class="muted">"Дождёмся конца шага и уберём всё с сервера"</p>
        </Show>
    }
}

#[component]
pub fn PlanView(plan: ServerPlan) -> impl IntoView {
    let host = Store::get().server.fields.host.get_untracked();
    let place = match country_name(&plan.country) {
        country if country.is_empty() => format!("{host}, страну узнать не удалось"),
        country => format!("{host}, {country}"),
    };
    let what = if plan.installed {
        "Ничего нового: прокси AIRoute уже стоит, его ключи и порт сохранятся"
    } else {
        "Прокси VLESS Reality и запасной Hysteria2"
    };
    view! {
        <div class="srv-where">
            <Flag code=plan.country size=40 />
            <div><strong>{plan.system}</strong><span class="muted">{place}</span></div>
        </div>
        <dl class="srv-facts">
            <dt>"Поставим"</dt><dd>{what}</dd>
            <dt>"Порт"</dt><dd class="mono">{plan.port}", TCP и UDP"</dd>
        </dl>
        {(!plan.notes.is_empty()).then(|| view! {
            <ul class="srv-notes" aria-label="Что учесть">
                {plan.notes.into_iter().map(|note| view! { <li><Ico icon=Icon::ALERT class="small" />{note}</li> }).collect_view()}
            </ul>
        })}
        <p class="srv-print">"Отпечаток сервера "<span class="mono">{plan.fingerprint}</span></p>
    }
}

#[component]
pub fn NewPassword() -> impl IntoView {
    let fresh = Store::get().server.fields.fresh;
    let shown = RwSignal::new(false);
    let make = move |_| {
        if let Some(password) = password::random() {
            fresh.set(password);
            shown.set(true);
        }
    };
    view! {
        <div class="pf">
            <Secret id="srv-fresh" label="Новый пароль" value=fresh shown=shown node=focused() described="srv-rule" />
            <div class="btns srv-make">
                <Button on:click=make>"Придумать"</Button>
                <Show when=move || !fresh.with(String::is_empty)><CopyButton text=fresh label="Скопировать пароль" /></Show>
            </div>
            <p class="pf-note" id="srv-rule">"Не меньше 8 знаков. Запишите его: программа пароль не сохраняет"</p>
        </div>
    }
}

#[component]
pub fn KeyLocked() -> impl IntoView {
    let passphrase = Store::get().server.fields.passphrase;
    view! { <Secret id="srv-passphrase" label="Пароль от ключа" value=passphrase shown=RwSignal::new(false) node=focused() /> }
}

#[component]
pub fn KeyChanged(fingerprint: String) -> impl IntoView {
    view! { <p class="srv-print">"Новый отпечаток "<span class="mono">{fingerprint}</span></p> }
}

#[component]
pub fn PortClosed(port: u16) -> impl IntoView {
    let host = Store::get().server.fields.host.get_untracked();
    view! {
        <dl class="srv-facts">
            <dt>"Сервер"</dt><dd class="mono">{host}</dd>
            <dt>"Открыть"</dt><dd class="mono">{port}", TCP и UDP"</dd>
        </dl>
    }
}
