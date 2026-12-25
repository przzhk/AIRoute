//! Настройка своего сервера и уборка прокси с него. Живёт вне страниц, как установка инструментов: лист можно
//! закрыть и уйти в другой раздел, а ход, вопросы и введённое ждут там же. Секреты лежат только здесь и
//! стираются, как только работа кончена.

use super::{quietly, AppState, Pings, Toasts};
use crate::ipc::{api, on};
use airoute_contract::{
    Applied, ServerAuth, ServerDone, ServerLogin, ServerPlan, ServerProgress, ServerReply, ServerView, SERVER_CANCELLED, SERVER_CLOSED,
};
use leptos::prelude::*;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

/// Где сейчас настройка: каждый шаг, на котором программа ждёт человека, и ожидание самой программы.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Screen {
    #[default]
    Login,
    Busy(Work),
    Plan(ServerPlan),
    NewPassword,
    KeyLocked,
    KeyChanged(String),
    PortClosed(u16),
    Slowed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    Connect,
    Install,
    Check,
    Remove,
}

/// Что убираем с сервера.
#[derive(Clone, Debug, PartialEq)]
pub struct Removal {
    pub server: ServerView,
    /// Названия прокси, которые пропадут из списка.
    pub names: Vec<String>,
}

/// Вход на сервер, как его набирают.
#[derive(Clone, Copy)]
pub struct Fields {
    pub host: RwSignal<String>,
    /// Пусто — обычный 22.
    pub port: RwSignal<String>,
    pub user: RwSignal<String>,
    pub password: RwSignal<String>,
    /// Файл ключа вместо пароля.
    pub key: RwSignal<Option<String>>,
    pub passphrase: RwSignal<String>,
    /// Новый пароль, если его потребовал хостинг.
    pub fresh: RwSignal<String>,
}

impl Fields {
    fn new() -> Fields {
        let text = || RwSignal::new(String::new());
        Fields {
            host: text(),
            port: text(),
            user: RwSignal::new("root".into()),
            password: text(),
            key: RwSignal::new(None),
            passphrase: text(),
            fresh: text(),
        }
    }

    fn clear(self) {
        for field in [self.host, self.port, self.password, self.passphrase, self.fresh] {
            field.set(String::new());
        }
        self.user.set("root".into());
        self.key.set(None);
    }

    /// Всё ли набрано, чтобы идти на сервер.
    pub fn ready(self) -> bool {
        self.login().is_some()
    }

    fn login(self) -> Option<ServerLogin> {
        let host = self.host.with(|host| host.trim().trim_start_matches('[').trim_end_matches(']').to_string());
        let port = self.port.with(|port| match port.trim() {
            "" => Some(22),
            port => port.parse::<u16>().ok().filter(|&port| port > 0),
        })?;
        let auth = match self.key.get() {
            Some(path) => ServerAuth::Key { path, passphrase: self.passphrase.get() },
            None => ServerAuth::Password(Some(self.password.get()).filter(|p| !p.is_empty())?),
        };
        let user = self.user.with(|user| if user.trim().is_empty() { "root".to_string() } else { user.trim().to_string() });
        (!host.is_empty() && !host.contains(char::is_whitespace)).then_some(ServerLogin { host, port, user, auth })
    }
}

/// Ответ любой из команд.
enum Answer {
    Reply(ServerReply),
    Done(ServerDone),
    /// Поставленное на сервер убрано кнопкой после неудачной проверки.
    Undone,
}

#[derive(Clone, Copy)]
pub struct ServerSetup {
    pub fields: Fields,
    pub screen: RwSignal<Screen>,
    pub removal: RwSignal<Option<Removal>>,
    /// Почему последняя попытка не удалась.
    pub error: RwSignal<Option<String>>,
    /// Что и насколько делает программа.
    pub progress: RwSignal<Option<ServerProgress>>,
    pub cancelling: RwSignal<bool>,
    /// Установка уже начиналась и оборвалась: следующая попытка продолжает её.
    pub interrupted: RwSignal<bool>,
    /// Просят показать лист.
    pub shown: RwSignal<bool>,
    /// Сколько раз прокси добавлен: по нему мастер идёт дальше.
    pub added: RwSignal<u32>,
    /// Сколько раз работа кончилась: по нему закрывается лист.
    pub finished: RwSignal<u32>,
    /// Сколько открытых мест сейчас показывают настройку.
    viewers: RwSignal<u32>,
    trusted: StoredValue<Option<String>>,
    listening: StoredValue<bool>,
    app: AppState,
    toasts: Toasts,
    pings: Pings,
}

impl ServerSetup {
    pub(super) fn new(app: AppState, toasts: Toasts, pings: Pings) -> ServerSetup {
        ServerSetup {
            fields: Fields::new(),
            screen: RwSignal::new(Screen::Login),
            removal: RwSignal::new(None),
            error: RwSignal::new(None),
            progress: RwSignal::new(None),
            cancelling: RwSignal::new(false),
            interrupted: RwSignal::new(false),
            shown: RwSignal::new(false),
            added: RwSignal::new(0),
            finished: RwSignal::new(0),
            viewers: RwSignal::new(0),
            trusted: StoredValue::new(None),
            listening: StoredValue::new(false),
            app,
            toasts,
            pings,
        }
    }

    /// Настройка сейчас на экране: в листе или в мастере.
    pub fn visible(self) -> bool {
        self.viewers.with(|n| *n > 0)
    }

    /// Есть что показать: работа идёт, ждёт ответа или кончилась неудачей, о которой ещё не читали.
    pub fn pending(self) -> bool {
        self.screen.with(|screen| *screen != Screen::Login) || self.error.with(Option::is_some)
    }

    fn busy(self) -> bool {
        self.screen.with_untracked(|screen| matches!(screen, Screen::Busy(_)))
    }

    /// Место, где видна настройка; вызывать в теле компонента.
    pub fn watch(self) {
        self.viewers.update(|n| *n += 1);
        on_cleanup(move || {
            self.viewers.try_update(|n| *n = n.saturating_sub(1));
        });
    }

    /// Закрыли лист или мастер. Не начатое забывается вместе с паролем, начатое ждёт.
    pub fn dismiss(self) {
        self.shown.set(false);
        if self.screen.with_untracked(|screen| *screen == Screen::Login) {
            self.reset();
        }
    }

    fn reset(self) {
        self.fields.clear();
        self.screen.set(Screen::Login);
        self.removal.set(None);
        self.error.set(None);
        self.interrupted.set(false);
        self.shown.set(false);
        self.trusted.set_value(None);
    }

    /// «Убрать с сервера»: пароль спрашиваем заново, адрес и имя помним. Идущую работу не трогаем — показываем.
    pub fn remove_from(self, removal: Removal) {
        if !self.busy() {
            self.reset();
            self.fields.host.set(removal.server.host.clone());
            self.fields.port.set(removal.server.port.to_string());
            self.fields.user.set(removal.server.user.clone());
            self.removal.set(Some(removal));
        }
        self.shown.set(true);
    }

    fn work(self) -> Work {
        if self.removal.with_untracked(Option::is_some) {
            Work::Remove
        } else {
            Work::Connect
        }
    }

    /// Войти на сервер: осмотреть перед установкой или убрать с него своё.
    pub fn connect(self) {
        let Some(login) = untrack(|| self.fields.login()).filter(|_| !self.busy()) else { return };
        let trusted = self.trusted.get_value();
        match self.removal.get_untracked() {
            Some(removal) => {
                self.run(Work::Remove, async move { api::server_remove(removal.server.id, login, trusted).await.map(Answer::Reply) })
            }
            None => self.run(Work::Connect, async move { api::server_connect(login, trusted).await.map(Answer::Reply) }),
        }
    }

    /// Человек подтвердил, что сервер переустанавливали.
    pub fn trust(self, fingerprint: String) {
        self.trusted.set_value(Some(fingerprint));
        self.connect();
    }

    pub fn change_password(self) {
        let new = self.fields.fresh.get_untracked();
        if new.is_empty() || self.busy() {
            return;
        }
        let fields = self.fields;
        self.run(self.work(), async move {
            let reply = api::server_new_password(new.clone()).await?;
            // дальше на сервер входят с новым
            fields.password.set(new);
            fields.fresh.set(String::new());
            Ok(Answer::Reply(reply))
        });
    }

    pub fn install(self) {
        if !self.busy() {
            self.run(Work::Install, async { api::server_install().await.map(Answer::Done) });
        }
    }

    /// Порт открыли в панели хостинга.
    pub fn check(self) {
        if !self.busy() {
            self.run(Work::Check, async { api::server_check().await.map(Answer::Done) });
        }
    }

    /// Убрать с сервера поставленное или найденное, пока вход ещё держит программа.
    pub fn undo(self) {
        if !self.busy() {
            self.run(Work::Remove, async { api::server_cancel(true).await.map(|()| Answer::Undone) });
        }
    }

    /// Прокси на сервере уже стоит, а в списке этого сервера нет: кроме плана, убрать его неоткуда.
    pub fn orphan(self, installed: bool, servers: &[ServerView]) -> bool {
        orphan(installed, self.fields.login().as_ref(), servers)
    }

    /// Прервать идущее: ответ придёт от самой команды.
    pub fn cancel(self) {
        if self.busy() && !self.cancelling.get_untracked() {
            self.cancelling.set(true);
            quietly(api::server_cancel(false), |()| {});
        }
    }

    /// Вернуться ко входу: набранное остаётся, вход на сервер программа закрывает.
    pub fn back(self) {
        self.screen.set(Screen::Login);
        self.error.set(None);
        quietly(api::server_cancel(false), |()| {});
    }

    /// Сервера больше нет или трогать его не нужно: прокси и запись о нём уходят из списка.
    pub fn forget(self) {
        let Some(removal) = self.removal.get_untracked() else { return };
        spawn_local(async move {
            let done = async {
                let mut applied = api::server_forget(removal.server.id).await?;
                for id in removal.server.proxies {
                    applied = api::remove_proxy(id).await?;
                }
                Ok::<_, String>(applied)
            };
            match done.await {
                Ok(applied) => {
                    self.finish(applied, "Прокси убраны из списка");
                }
                Err(e) => self.error.set(Some(e)),
            }
        });
    }

    fn listen(self) {
        if !self.listening.get_value() {
            self.listening.set_value(true);
            on("server", move |progress| self.progress.set(Some(progress)));
        }
    }

    fn run(self, work: Work, request: impl Future<Output = Result<Answer, String>> + 'static) {
        self.listen();
        let from = self.screen.get_untracked();
        self.error.set(None);
        self.progress.set(None);
        self.cancelling.set(false);
        self.screen.set(Screen::Busy(work));
        spawn_local(async move {
            match request.await {
                Ok(answer) => self.answered(from, answer),
                Err(e) => self.failed(from, work, e),
            }
        });
    }

    fn answered(self, from: Screen, answer: Answer) {
        let next = match answer {
            Answer::Reply(ServerReply::Ready(plan)) => Screen::Plan(plan),
            Answer::Reply(ServerReply::NewPassword) => Screen::NewPassword,
            Answer::Reply(ServerReply::KeyLocked) => {
                if from == Screen::KeyLocked {
                    self.error.set(Some("Пароль от ключа не подошёл".into()));
                }
                Screen::KeyLocked
            }
            Answer::Reply(ServerReply::KeyChanged { fingerprint }) => Screen::KeyChanged(fingerprint),
            Answer::Reply(ServerReply::Removed(applied)) => return self.finish(*applied, "Прокси убран с сервера"),
            Answer::Undone => return self.undone(),
            Answer::Done(ServerDone::Works(applied)) => {
                let host = self.fields.host.get_untracked();
                let added = applied.state.servers.iter().filter(|server| server.host.eq_ignore_ascii_case(host.trim()));
                added.flat_map(|server| &server.proxies).for_each(|id| self.pings.ask(id.clone(), None));
                self.finish(*applied, "Прокси на вашем сервере добавлен");
                return self.added.update(|n| *n += 1);
            }
            Answer::Done(ServerDone::PortClosed { port }) => {
                if matches!(from, Screen::PortClosed(_)) {
                    self.error.set(Some(format!("Порт {port} всё ещё закрыт")));
                }
                Screen::PortClosed(port)
            }
            Answer::Done(ServerDone::Slowed) => Screen::Slowed,
        };
        self.screen.set(next);
        self.call_back();
    }

    fn failed(self, from: Screen, work: Work, error: String) {
        let cancelled = error == SERVER_CANCELLED || self.cancelling.get_untracked();
        let stays = stays(&from, work, &error, cancelled);
        self.interrupted.set(!cancelled && !stays && matches!(work, Work::Install | Work::Check));
        self.screen.set(if stays { from } else { Screen::Login });
        if !cancelled {
            self.error.set(Some(error));
            self.call_back();
        }
    }

    /// Пока человека нет на месте, о вопросе или неудаче говорит сообщение.
    fn call_back(self) {
        if self.viewers.get_untracked() == 0 {
            let host = self.fields.host.get_untracked();
            self.toasts.ok(format!("Настройка сервера {host} ждёт вас в разделе «Прокси»"));
        }
    }

    /// Забыть всё набранное и закрыть лист: работа кончена или её оставляют как есть.
    pub fn close(self) {
        self.reset();
        self.finished.update(|n| *n += 1);
    }

    fn undone(self) {
        self.close();
        self.toasts.ok("Убрано с сервера");
        quietly(api::state(), move |state| self.app.publish(state));
    }

    /// Всё вышло. Сообщения программы; если их нет, говорим сами.
    fn finish(self, applied: Applied, said: &str) {
        self.app.publish(applied.state);
        if applied.msgs.is_empty() {
            self.toasts.ok(said);
        }
        self.toasts.show_all(&applied.msgs);
        self.close();
    }
}

fn orphan(installed: bool, login: Option<&ServerLogin>, servers: &[ServerView]) -> bool {
    installed && login.is_some_and(|l| !servers.iter().any(|s| s.port == l.port && s.host.eq_ignore_ascii_case(&l.host)))
}

/// Остаться ли на экране после неудачи. Вопрос остаётся на месте, чтобы ответить ещё раз; план и проверка без
/// входа бессмысленны, и когда он закрылся сам — тоже: назад ко входу.
fn stays(from: &Screen, work: Work, error: &str, cancelled: bool) -> bool {
    error != SERVER_CLOSED
        && match from {
            Screen::NewPassword | Screen::KeyLocked => !cancelled,
            Screen::PortClosed(_) | Screen::Slowed => work == Work::Remove,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_closed_by_idling_leads_back_to_the_login() {
        for (from, work) in [(Screen::PortClosed(443), Work::Remove), (Screen::Slowed, Work::Remove), (Screen::NewPassword, Work::Connect)] {
            assert!(stays(&from, work, "Связь с сервером прервалась.", false), "{from:?}");
            assert!(!stays(&from, work, SERVER_CLOSED, false), "{from:?}");
        }
        assert!(!stays(&Screen::PortClosed(443), Work::Check, "Связь с сервером прервалась.", false));
    }

    #[test]
    fn removal_from_the_plan_is_offered_only_for_a_server_that_is_not_in_the_list() {
        let login = ServerLogin { host: "vps.example".into(), port: 22, user: "root".into(), auth: ServerAuth::Password("p".into()) };
        let listed = |host: &str, port| [ServerView { id: "s".into(), host: host.into(), port, user: "root".into(), proxies: vec![] }];
        assert!(orphan(true, Some(&login), &[]));
        assert!(orphan(true, Some(&login), &listed("vps.example", 2222)));
        assert!(!orphan(true, Some(&login), &listed("VPS.example", 22)));
        assert!(!orphan(false, Some(&login), &[]) && !orphan(true, None, &[]));
    }
}
