//! «Настроить свой сервер»: вход, план, ход и всё, о чём программа переспрашивает. Один поток в листе
//! «Прокси» и на первом шаге мастера: обрамление у них своё, заголовки, содержимое и кнопки общие.

mod entry;
mod login;
mod password;
mod paste;
mod screens;

pub use entry::{RemoveFromServer, ServerPending};

use crate::components::button::{Button, Variant};
use crate::components::ico::{Ico, Icon};
use crate::ipc::host;
use crate::store::{Screen, ServerSetup, Store, Work};
use leptos::html::Div;
use leptos::prelude::*;
use login::LoginForm;
use screens::{KeyChanged, KeyLocked, NewPassword, PlanView, PortClosed, Trail};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlElement, ScrollIntoViewOptions, ScrollLogicalPosition};

/// Заголовок того, что сейчас на экране.
pub fn title(server: ServerSetup) -> &'static str {
    let removing = server.removal.with(Option::is_some);
    server.screen.with(|screen| match screen {
        Screen::Login if removing => "Убрать прокси с сервера",
        Screen::Login => "Настройте свой сервер",
        Screen::Busy(Work::Connect) => "Смотрим на сервер",
        Screen::Busy(Work::Install) => "Настраиваем сервер",
        Screen::Busy(Work::Check) => "Проверяем связь",
        Screen::Busy(Work::Remove) => "Убираем с сервера",
        Screen::Plan(_) => "Вот что будет сделано",
        Screen::NewPassword => "Придумайте новый пароль",
        Screen::KeyLocked => "Файл ключа защищён паролем",
        Screen::KeyChanged(_) => "Сервер представился по-другому",
        Screen::PortClosed(_) => "Снаружи порт закрыт",
        Screen::Slowed => "Связь с сервером замедлена",
    })
}

/// Пояснение под заголовком; пусто, когда всё понятно без него.
pub fn text(server: ServerSetup) -> &'static str {
    let removing = server.removal.with(Option::is_some);
    server.screen.with(|screen| match screen {
        Screen::Login if removing => "Программа войдёт на сервер и удалит свой прокси. Остальное на сервере не тронет",
        Screen::Login => "Подойдёт свежий сервер с Debian или Ubuntu. Адрес, имя и пароль есть в письме хостинга",
        Screen::Busy(Work::Install) => "Это займёт пару минут. Можно заняться другим: работа продолжится",
        Screen::NewPassword => "Хостинг требует сменить пароль при первом входе. Программа сменит его на сервере",
        Screen::KeyChanged(_) => {
            "Так бывает после переустановки системы, но так же выглядит подмена. Пароль на сервер не отправлен. Продолжайте, только если переустанавливали сервер"
        }
        Screen::PortClosed(_) => "Прокси установлен, но связаться с ним не получается. Откройте порт в панели хостинга и проверьте ещё раз",
        Screen::Slowed => "Она обрывается после первых килобайт. Обычно так бывает, когда провайдер замедляет этот хостинг: поможет сервер у другого",
        _ => "",
    })
}

/// Enter и главная кнопка.
pub fn submit(server: ServerSetup) {
    match server.screen.get_untracked() {
        Screen::Login => {
            login::settle(server.fields);
            server.connect();
        }
        Screen::KeyLocked => server.connect(),
        Screen::Plan(_) => server.install(),
        Screen::NewPassword => server.change_password(),
        // безопасный выбор — не продолжать
        Screen::KeyChanged(_) => server.back(),
        Screen::PortClosed(_) => server.check(),
        Screen::Slowed => server.undo(),
        Screen::Busy(_) => {}
    }
}

/// Фокус на заголовок листа или шага: новый экран читается с начала.
fn aim(root: NodeRef<Div>) {
    let heading = root
        .try_get_untracked()
        .flatten()
        .and_then(|root| root.closest("dialog, .setup-slide").ok().flatten()?.query_selector("h1, h2").ok().flatten());
    if let Some(heading) = heading.and_then(|h| h.dyn_into::<HtmlElement>().ok()) {
        let _ = heading.focus();
    }
}

fn reveal(element: &HtmlElement) {
    let nearest = ScrollIntoViewOptions::new();
    nearest.set_block(ScrollLogicalPosition::Nearest);
    element.scroll_into_view_with_scroll_into_view_options(&nearest);
}

#[component]
pub fn ServerBody() -> impl IntoView {
    let server = Store::get().server;
    server.watch();
    let root = NodeRef::<Div>::new();
    let screen = Memo::new(move |_| server.screen.get());
    // у экранов с полем фокус берёт поле, у остальных — заголовок
    Effect::new(move |previous: Option<Screen>| {
        let now = screen.get();
        let typed = matches!(now, Screen::Login | Screen::NewPassword | Screen::KeyLocked);
        if previous.is_some_and(|previous| previous != now) && !typed {
            request_animation_frame(move || aim(root));
        }
        now
    });
    // в низком окне ошибка под полями оказалась бы за нижним краем; кадр спустя, чтобы фокус поля не увёл обратно
    let trouble = NodeRef::<Div>::new();
    Effect::new(move |_| {
        if let Some(trouble) = trouble.get() {
            request_animation_frame(move || request_animation_frame(move || reveal(&trouble)));
        }
    });
    let said = move || match screen.get() {
        Screen::Busy(work) => {
            let (i, list) = screens::at(server, work);
            format!("{}, шаг {} из {}", list[i].1, i + 1, list.len())
        }
        _ => String::new(),
    };
    view! {
        <div class="srv" node_ref=root>
            {move || match screen.get() {
                Screen::Login => view! { <LoginForm /> }.into_any(),
                Screen::Busy(work) => view! { <Trail work=work /> }.into_any(),
                Screen::Plan(plan) => view! { <PlanView plan=plan /> }.into_any(),
                Screen::NewPassword => view! { <NewPassword /> }.into_any(),
                Screen::KeyLocked => view! { <KeyLocked /> }.into_any(),
                Screen::KeyChanged(fingerprint) => view! { <KeyChanged fingerprint=fingerprint /> }.into_any(),
                Screen::PortClosed(port) => view! { <PortClosed port=port /> }.into_any(),
                Screen::Slowed => ().into_any(),
            }}
            <p class="sr" role="status">{said}</p>
            {move || server.error.get().map(|error| view! {
                <div class="callout" role="alert" node_ref=trouble>
                    <Ico icon=Icon::ALERT />
                    <span>{error}</span>
                </div>
            })}
        </div>
    }
}

/// «Только из списка»: вопрос перед тем, как прокси пропадут из списка.
fn forget(server: ServerSetup) {
    let question = "Убрать прокси только из списка? На сервере они останутся работать".to_string();
    spawn_local(async move {
        if host::ask(question).await == Ok(true) {
            server.forget();
        }
    });
}

/// «Убрать с сервера» с плана: прокси там мог ставить другой компьютер, поэтому сначала вопрос.
fn uninstall(server: ServerSetup) {
    let question = "Убрать прокси AIRoute с сервера? Если им пользуется другой ваш компьютер, он останется без прокси".to_string();
    spawn_local(async move {
        if host::ask(question).await == Ok(true) {
            server.undo();
        }
    });
}

/// Кнопки текущего экрана; главная отправляет форму.
#[component]
pub fn ServerActions(
    /// Лист закрывается кнопкой «Отмена»; у мастера вместо неё своя слева.
    #[prop(optional, into)]
    on_close: Option<Callback<()>>,
) -> impl IntoView {
    let server = Store::get().server;
    let screen = Memo::new(move |_| server.screen.get());
    let removing = Memo::new(move |_| server.removal.with(Option::is_some));
    let fields = server.fields;
    let listed = Store::get().app.pick(|state| state.map(|state| state.servers.clone()).unwrap_or_default());
    let back = move || view! { <Button variant=Variant::Ghost on:click=move |_| server.back()>"Назад"</Button> };
    let primary = |label: &'static str| view! { <Button kind="submit" variant=Variant::Primary>{label}</Button> };
    move || match screen.get() {
        Screen::Login => {
            let waiting = Signal::derive(move || !fields.ready());
            let label = move || match () {
                () if removing.get() => "Убрать с сервера",
                () if server.interrupted.get() => "Продолжить",
                () if server.error.with(Option::is_some) => "Проверить ещё раз",
                () => "Проверить сервер",
            };
            let variant = Signal::derive(move || if removing.get() { Variant::Danger } else { Variant::Primary });
            view! {
                {removing.get().then(|| view! {
                    <Button variant=Variant::Ghost on:click=move |_| forget(server)>"Только из списка"</Button>
                    <span class="grow"></span>
                })}
                {on_close.map(|close| view! { <Button variant=Variant::Ghost on:click=move |_| close.run(())>"Отмена"</Button> })}
                <Button kind="submit" variant=variant disabled=waiting>{label}</Button>
            }
            .into_any()
        }
        Screen::Busy(work) => {
            // проверку и уборку после неё прерывать нечем: отмена там значит «убрать всё»
            let stoppable = matches!(work, Work::Connect | Work::Install) || removing.get();
            stoppable
                .then(|| {
                    view! {
                        <Button disabled=server.cancelling on:click=move |_| server.cancel()>
                            {move || if server.cancelling.get() { "Отменяем" } else { "Отменить" }}
                        </Button>
                    }
                })
                .into_any()
        }
        Screen::Plan(plan) => {
            let installed = plan.installed;
            let remove = move || {
                listed.with(|servers| server.orphan(installed, servers)).then(|| {
                    view! { <Button variant=Variant::Ghost on:click=move |_| uninstall(server)>"Убрать с сервера"</Button> }
                })
            };
            view! { {back()} {remove} {primary(if installed { "Проверить и добавить" } else { "Установить прокси" })} }.into_any()
        }
        Screen::NewPassword => {
            let short = Signal::derive(move || fields.fresh.with(|p| p.chars().count() < 8));
            view! { {back()} <Button kind="submit" variant=Variant::Primary disabled=short>"Сменить пароль"</Button> }.into_any()
        }
        Screen::KeyLocked => {
            let empty = Signal::derive(move || fields.passphrase.with(String::is_empty));
            view! { {back()} <Button kind="submit" variant=Variant::Primary disabled=empty>"Войти"</Button> }.into_any()
        }
        Screen::KeyChanged(fingerprint) => view! {
            <Button variant=Variant::Ghost on:click=move |_| server.trust(fingerprint.clone())>"Я переустанавливал сервер"</Button>
            {primary("Не продолжать")}
        }
        .into_any(),
        Screen::PortClosed(_) => view! {
            <Button variant=Variant::Ghost on:click=move |_| server.undo()>"Убрать с сервера"</Button>
            {primary("Проверить снова")}
        }
        .into_any(),
        Screen::Slowed => view! {
            <Button variant=Variant::Ghost on:click=move |_| server.close()>"Закрыть"</Button>
            {primary("Убрать с сервера")}
        }
        .into_any(),
    }
}
