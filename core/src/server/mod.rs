//! Настройка своего сервера по SSH: что и в каком порядке делается. Пароли и ключ живут только в памяти этого входа.
//!
//! Решения принимаются здесь, на этом компьютере; на сервере работает один сценарий (setup.sh), который паролей
//! не видит. Всё, что касается мира за пределами SSH (проверка прокси, скачивание, обход через прокси), задаёт `World`.

mod net;
mod reply;
mod ssh;
#[cfg(test)]
mod tests;

pub use net::Network;

use crate::link::country::{self, Answer, Verdict};
use crate::relay::Stream;
use airoute_contract::{ServerAuth, ServerLogin, ServerPlan, ServerProgress, ServerStep, SERVER_CANCELLED, SERVER_CLOSED};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use reply::{Client, Decision, Facts, Reply};
use sha2::{Digest, Sha256};
use std::future::Future;
use std::time::Duration;
use tokio::sync::watch;
use zeroize::Zeroizing;

/// Та же версия, что у программы. На уже настроенном сервере остаётся та, с которой его настроили: повторный
/// запуск программу там не заменяет.
const RELEASE: &str = "https://github.com/SagerNet/sing-box/releases/download/v1.14.10/sing-box-1.14.10-linux";
// суммы официальных файлов релиза (поле digest в API GitHub), сборки musl статические
const SHA_AMD64: &str = "24a403542634e41096e485a3ecf771a536a809450d31fe1794d41eba38ea4182";
const SHA_ARM64: &str = "a7d6e6d3a77e572735994a3dda96a48f60b454463d2b03a6fa65bf783e3726a1";
/// Под чей сайт маскируется Reality: TLS 1.3, HTTP/2, без переадресации.
const SNI: &str = "dl.google.com";
const SCRIPT: &str = include_str!("setup.sh");

const NO_COUNTRY: &str = "Страну сервера узнать не удалось, поэтому пока неизвестно, открываются ли из неё сервисы ИИ. \
    Проверим ещё раз вместе со связью.";
/// Сколько сценарий может молчать: при установке сервер сам скачивает 30 МБ (не дольше 300 с).
const QUICK: Duration = Duration::from_secs(45);
const INSTALL: Duration = Duration::from_secs(360);

#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    Input(&'static str),
    Unreachable,
    HostKeyChanged(String),
    AuthFailed,
    KeyRejected,
    KeyOnly,
    Prompt,
    KeyBad,
    KeyLocked,
    Passphrase,
    OldSsh,
    NoShell,
    NoAdmin,
    WeakPassword,
    BlockedCountry(String),
    Unsupported,
    NoInit,
    LowMemory,
    NoSpace,
    ReadOnly,
    DirTaken,
    PortsBusy,
    PortTaken(u16),
    Download,
    Checksum,
    Firewall,
    Service,
    /// Прежняя установка не запускается: отката не было, она на сервере.
    Broken,
    RemoveFailed,
    NotInstalled,
    Busy,
    Interrupted,
    Garbled,
    OpenProxy,
    Check(String),
    Closed,
    Cancelled,
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        use Fail::*;
        let text = match self {
            Input(text) => text,
            Unreachable => "Сервер не отвечает. Проверьте адрес и порт и что сервер включён. Иногда адрес заблокирован у вашего провайдера.",
            HostKeyChanged(_) => "Сервер представился не так, как в прошлый раз.",
            AuthFailed => "Сервер не принял имя или пароль. Если они верные, на сервере может быть запрещён вход под root по паролю. Уточните это у хостинга.",
            KeyRejected => "Сервер не принял этот ключ. Проверьте имя пользователя и файл ключа.",
            KeyOnly => "Сервер пускает только по ключу. Выберите файл ключа.",
            Prompt => "Сервер спрашивает не только пароль, например код из приложения. Такой вход программа не поддерживает.",
            KeyBad => "Не получилось прочитать файл ключа. Выберите другой файл или войдите по паролю.",
            KeyLocked => "Файл ключа защищён паролем. Введите его.",
            Passphrase => "Пароль к файлу ключа не подходит.",
            OldSsh => "На сервере слишком старая система. Переустановите на нём свежую Debian или Ubuntu в панели хостинга.",
            NoShell => "Войти удалось, но сервер не выполняет команды. Нужен обычный сервер с Linux.",
            NoAdmin => "У этого пользователя нет прав администратора. Войдите под root.",
            WeakPassword => "Сервер не принял новый пароль. Придумайте длиннее, с буквами разного регистра, цифрами и знаками.",
            BlockedCountry(code) => return write!(f, "Сервер находится в стране, откуда сервисы ИИ не работают ({code}). Нужен сервер в другой стране."),
            Unsupported | NoInit => "Такая система не подходит. Установите в панели хостинга Debian или Ubuntu.",
            LowMemory => "На сервере мало памяти: нужно не меньше 256 МБ.",
            NoSpace => "На сервере не хватает места: нужно 150 МБ.",
            ReadOnly => "Диск сервера открыт только для чтения. Напишите в поддержку хостинга.",
            DirTaken => "На сервере уже есть /opt/airoute или служба с таким именем, и создала их не программа. Мы их не трогаем.",
            PortsBusy => "Порты 443 и 8443 на сервере заняты другими программами. Освободите один из них или возьмите другой сервер.",
            PortTaken(port) => return write!(f, "Порт {port} на сервере только что заняла другая программа. Начните настройку заново."),
            Download | Checksum => "Не получилось передать программу прокси на сервер целой. Попробуйте ещё раз.",
            Firewall => "Не получилось открыть порт в брандмауэре сервера. Всё, что успели сделать, убрано.",
            Service => "Прокси не запустился на сервере. Всё, что успели поставить, убрано.",
            Broken => "Прокси на сервере стоит, но не запускается. Уберите его с сервера и настройте заново.",
            RemoveFailed => "Не получилось убрать всё с сервера. Попробуйте ещё раз.",
            NotInstalled => "На этом сервере нет установки AIRoute.",
            Busy => "На сервере ещё идёт прошлая установка. Подождите минуту и попробуйте ещё раз.",
            Interrupted => "Связь с сервером прервалась. Попробуйте ещё раз: начатое не потеряется.",
            Garbled => "Сервер ответил непонятно. Попробуйте ещё раз или переустановите на нём Debian или Ubuntu.",
            OpenProxy => "Прокси на сервере пускал без пароля, поэтому программа его убрала. Попробуйте ещё раз.",
            Check(why) => return write!(f, "Не получилось проверить прокси: {why}"),
            Closed => SERVER_CLOSED,
            Cancelled => SERVER_CANCELLED,
        };
        f.write_str(text)
    }
}

pub enum Auth {
    Password(Zeroizing<String>),
    Key { path: String, passphrase: Zeroizing<String> },
}

/// Проверенный вход на сервер.
pub struct Login {
    pub host: String,
    pub port: u16,
    pub user: String,
    auth: Auth,
}

impl Login {
    /// Забирает секрет из присланного, не копируя его, и проверяет всё, что дальше попадёт в команды и ссылки.
    pub fn new(login: ServerLogin) -> Result<Login, Fail> {
        let ServerLogin { host, port, user, auth } = login;
        let auth = match auth {
            ServerAuth::Password(p) => Auth::Password(Zeroizing::new(p)),
            ServerAuth::Key { path, passphrase } => Auth::Key { path, passphrase: Zeroizing::new(passphrase) },
        };
        let host = host.trim().trim_start_matches('[').trim_end_matches(']').to_string();
        let name = host.len() <= 253
            && host.chars().any(|c| c.is_ascii_alphanumeric())
            && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
        if !(name || host.parse::<std::net::Ipv6Addr>().is_ok()) {
            return Err(Fail::Input("Введите адрес сервера: IP-адрес или имя."));
        }
        if port == 0 {
            return Err(Fail::Input("Порт — число от 1 до 65535."));
        }
        let user = user.trim().to_string();
        let plain = |c: char| c.is_ascii_alphanumeric() || "_.-$".contains(c);
        if user.is_empty() || user.len() > 32 || user.starts_with('-') || !user.chars().all(plain) {
            return Err(Fail::Input("Проверьте имя пользователя: обычно это root."));
        }
        match &auth {
            // перевод строки в пароле ушёл бы серверу второй строкой
            Auth::Password(p) if p.is_empty() || p.len() > 1024 || p.chars().any(char::is_control) => Err(Fail::Input("Введите пароль.")),
            Auth::Key { path, .. } if path.trim().is_empty() => Err(Fail::Input("Выберите файл ключа.")),
            _ => Ok(Login { host, port, user, auth }),
        }
    }

    fn again(&self, password: Zeroizing<String>) -> Login {
        Login { host: self.host.clone(), port: self.port, user: self.user.clone(), auth: Auth::Password(password) }
    }
}

/// Кнопка «Отмена» для идущего шага.
#[derive(Clone, Default)]
pub struct Cancel(watch::Sender<bool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Шаг, который можно бросить на полпути. Нажатое, пока он доканчивался, тоже отмена.
    async fn guard<T>(&self, step: impl Future<Output = Result<T, Fail>>) -> Result<T, Fail> {
        let mut cancelled = self.0.subscribe();
        tokio::select! {
            biased;
            _ = cancelled.wait_for(|c| *c) => Err(Fail::Cancelled),
            done = step => if self.is_cancelled() { Err(Fail::Cancelled) } else { done },
        }
    }
}

/// Прокси, который проверяется с этого компьютера.
pub struct Candidate {
    pub url: String,
    /// Та же ссылка с чужими паролем и UUID: сервер обязан отказать.
    pub wrong_url: String,
    pub host: String,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Health {
    /// Данные прошли, с чужим паролем не пускает; внутри — откуда прокси выходит в интернет.
    Good(Verdict),
    /// Пускает без пароля.
    Open,
    /// Не прошло ничего.
    Silent,
    /// Соединение есть, а данные обрываются.
    Stalled,
}

pub trait World: Send + Sync {
    fn progress(&self, progress: ServerProgress);
    /// Туннель через уже работающий прокси: на случай, когда напрямую до сервера не достучаться.
    fn tunnel(&self, host: &str, port: u16) -> impl Future<Output = Option<Box<dyn Stream>>> + Send;
    /// Архив прокси на этот компьютер: когда сервер не может скачать его сам.
    fn download(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, Fail>> + Send;
    fn check(&self, candidate: &Candidate) -> impl Future<Output = Result<Health, Fail>> + Send;
    /// По каким адресам сервер узнаёт свою страну выхода.
    fn trace_urls(&self) -> Vec<String>;
    /// Откуда брать sing-box для этой архитектуры и какой должна быть сумма архива.
    fn archive(&self, arch: &str) -> (String, String) {
        let sum = if arch == "arm64" { SHA_ARM64 } else { SHA_AMD64 };
        (format!("{RELEASE}-{arch}-musl.tar.gz"), sum.to_string())
    }
}

pub struct Link {
    pub url: String,
    pub works: bool,
}

pub enum Outcome {
    /// Обе ссылки, основная первой; добавлять стоит только рабочие.
    Works(Vec<Link>),
    PortClosed(u16),
    Slowed,
}

pub enum Opened {
    Open(Box<Server>),
    /// Хостинг требует сменить пароль; отпечаток пригодится при следующем соединении.
    Expired { login: Login, fingerprint: String },
}

#[derive(Clone, Copy, PartialEq)]
enum Elevation {
    Root,
    Sudo,
    SudoPassword,
}

/// Открытый вход на сервер.
pub struct Server {
    ssh: ssh::Ssh,
    pub login: Login,
    elevation: Elevation,
    /// Временная папка на сервере со сценарием.
    dir: String,
    plan: Option<(Facts, Decision)>,
    /// Что стоит на сервере и поставлено ли это сейчас.
    installed: Option<(Client, bool)>,
}

async fn connect(world: &impl World, login: &Login, trusted: Option<&str>) -> Result<ssh::Ssh, Fail> {
    let direct = match ssh::dial(&login.host, login.port).await {
        Ok(stream) => ssh::handshake(stream, trusted).await,
        Err(e) => Err(e),
    };
    let mut session = match direct {
        Err(Fail::Unreachable) => match world.tunnel(&login.host, login.port).await {
            Some(stream) => ssh::handshake(stream, trusted).await?,
            None => return Err(Fail::Unreachable),
        },
        other => other?,
    };
    session.login(&login.user, &login.auth).await?;
    Ok(session)
}

async fn say(session: &ssh::Ssh, command: &str, input: &[u8]) -> Result<ssh::Output, Fail> {
    session.exec(command, input, QUICK, &mut |_| {}).await
}

fn password_line(password: &str) -> Zeroizing<String> {
    let mut line = Zeroizing::new(String::with_capacity(password.len() + 1));
    line.push_str(password);
    line.push('\n');
    line
}

const WHO: &str = "sh -c 'echo AR:uid=$(id -u)'";

fn uid(output: &ssh::Output) -> Option<&str> {
    output.stdout.lines().find_map(|l| l.strip_prefix("AR:uid=")).map(str::trim)
}

/// Как получить права администратора. Пароль уходит только на вход sudo и только когда тот его спросит:
/// иначе он стал бы командой и попал в текст ошибки.
async fn elevation(session: &ssh::Ssh, uid: &str, auth: &Auth) -> Result<Elevation, Fail> {
    if uid == "0" {
        return Ok(Elevation::Root);
    }
    if say(session, "sudo -n true", &[]).await?.code == 0 {
        return Ok(Elevation::Sudo);
    }
    let Auth::Password(password) = auth else { return Err(Fail::NoAdmin) };
    let answer = say(session, &format!("sudo -S -k -p '' {WHO}"), password_line(password).as_bytes()).await?;
    match self::uid(&answer) {
        Some("0") => Ok(Elevation::SudoPassword),
        _ => Err(Fail::NoAdmin),
    }
}

/// Соединение, вход и сценарий на месте. Сервер при этом не меняется.
pub async fn open(world: &impl World, login: Login, trusted: Option<&str>, cancel: &Cancel) -> Result<Opened, Fail> {
    cancel.guard(enter(world, login, trusted)).await
}

async fn enter(world: &impl World, login: Login, trusted: Option<&str>) -> Result<Opened, Fail> {
    world.progress(ServerProgress { step: ServerStep::Connect, percent: None });
    let session = connect(world, &login, trusted).await?;
    let hello = say(&session, WHO, &[]).await?;
    let Some(uid) = uid(&hello) else {
        // просроченный пароль: вход принят, а команды не выполняются, пока его не сменят
        let complaint = format!("{}{}", hello.stdout, hello.stderr).to_lowercase();
        if matches!(login.auth, Auth::Password(_)) && complaint.contains("password") {
            let fingerprint = session.fingerprint.clone();
            session.close().await;
            return Ok(Opened::Expired { login, fingerprint });
        }
        return Err(Fail::NoShell);
    };
    let elevation = elevation(&session, uid, &login.auth).await?;
    let made = say(&session, "sh -c 'umask 077; mktemp -d /tmp/airoute.XXXXXXXXXX'", &[]).await?;
    let dir = made.stdout.trim().to_string();
    let ours = |name: &str| name.len() == 10 && name.chars().all(|c| c.is_ascii_alphanumeric());
    if !dir.strip_prefix("/tmp/airoute.").is_some_and(ours) {
        return Err(Fail::Garbled);
    }
    session.upload(&format!("{dir}/setup.sh"), SCRIPT.as_bytes(), &mut |_| {}).await?;
    Ok(Opened::Open(Box::new(Server { ssh: session, login, elevation, dir, plan: None, installed: None })))
}

/// Меняет просроченный пароль и входит с новым.
pub async fn change_password(world: &impl World, login: &Login, trusted: &str, new: Zeroizing<String>, cancel: &Cancel) -> Result<Opened, Fail> {
    let Auth::Password(old) = &login.auth else { return Err(Fail::Closed) };
    let printable = new.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    if !(8..=128).contains(&new.len()) || !printable || *new == **old {
        return Err(Fail::Input("Новый пароль: от 8 до 128 латинских букв, цифр и знаков, не такой, как прежний."));
    }
    let changed = cancel
        .guard(async {
            let session = connect(world, login, Some(trusted)).await?;
            let changed = session.change_password(old, &new).await;
            session.close().await;
            changed
        })
        .await;
    if matches!(changed, Err(Fail::Cancelled)) {
        return Err(Fail::Cancelled);
    }
    // сменился ли, говорит только вход с новым паролем
    match open(world, login.again(new), Some(trusted), cancel).await {
        Ok(Opened::Open(server)) => Ok(Opened::Open(server)),
        Ok(Opened::Expired { .. }) | Err(Fail::AuthFailed) => Err(changed.err().unwrap_or(Fail::WeakPassword)),
        Err(e) => Err(e),
    }
}

/// Обе ссылки на установленный прокси: Reality и запасная Hysteria2.
fn links(host: &str, c: &Client) -> [String; 2] {
    let host = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
    // sing-box сверяет отпечаток открытого ключа, а не всего сертификата
    let cert = rustls_pki_types::CertificateDer::from(c.cert.as_slice());
    let pin = webpki::EndEntityCert::try_from(&cert).map(|c| STANDARD.encode(Sha256::digest(c.subject_public_key_info().as_ref())));
    let pin: String = url::form_urlencoded::byte_serialize(pin.unwrap_or_default().as_bytes()).collect();
    [
        format!(
            "vless://{}@{host}:{}?type=tcp&security=reality&pbk={}&sid={}&sni={SNI}&fp=firefox&flow=xtls-rprx-vision",
            c.uuid, c.port, c.pbk, c.sid
        ),
        format!("hysteria2://{}@{host}:{}?obfs=salamander&obfs-password={}&sni={SNI}&pinSHA256={pin}", c.hy_password, c.port, c.obfs),
    ]
}

fn candidates(host: &str, c: &Client) -> [Candidate; 2] {
    let wrong = Client { uuid: "00000000-0000-4000-8000-000000000000".into(), hy_password: "0".repeat(32), ..c.clone() };
    let [reality, hysteria] = links(host, c);
    let [wrong_reality, wrong_hysteria] = links(host, &wrong);
    let of = |url, wrong_url| Candidate { url, wrong_url, host: host.to_string(), port: c.port };
    [of(reality, wrong_reality), of(hysteria, wrong_hysteria)]
}

/// Что значат две проверки вместе. Рабочие отмечены; `None` — не работает ни один.
fn verdict(health: &[Health; 2]) -> Result<Option<[bool; 2]>, Fail> {
    if health.contains(&Health::Open) {
        return Err(Fail::OpenProxy);
    }
    if let Some(Health::Good(Verdict::Blocked(code))) = health.iter().find(|h| matches!(h, Health::Good(Verdict::Blocked(_)))) {
        return Err(Fail::BlockedCountry(code.clone()));
    }
    let works = [&health[0], &health[1]].map(|h| matches!(h, Health::Good(_)));
    Ok(works.contains(&true).then_some(works))
}

impl Server {
    pub fn fingerprint(&self) -> &str {
        &self.ssh.fingerprint
    }

    /// Стоит ли на сервере то, что в этом входе ставили или нашли при осмотре и ещё не убрали.
    pub fn installed(&self) -> bool {
        self.installed.is_some() || self.plan.as_ref().is_some_and(|(_, decision)| decision.installed)
    }

    /// Выполняет сценарий с правами администратора и разбирает его ответ.
    async fn script(&self, args: &str, silence: Duration, on_line: &mut (dyn FnMut(&str) + Send)) -> Result<Reply, Fail> {
        let command = format!("sh {}/setup.sh {args}", self.dir);
        let output = match (self.elevation, &self.login.auth) {
            (Elevation::Root, _) => self.ssh.exec(&command, &[], silence, on_line).await?,
            (Elevation::Sudo, _) => self.ssh.exec(&format!("sudo -n {command}"), &[], silence, on_line).await?,
            (Elevation::SudoPassword, Auth::Password(password)) => {
                let command = format!("sudo -S -k -p '' {command}");
                self.ssh.exec(&command, password_line(password).as_bytes(), silence, on_line).await?
            }
            (Elevation::SudoPassword, Auth::Key { .. }) => return Err(Fail::NoAdmin),
        };
        let reply = Reply::parse(output.stdout.lines());
        let port = self.plan.as_ref().map_or(0, |p| p.1.port);
        match reply.error(port) {
            Some(error) => Err(error),
            None if output.code != 0 => Err(Fail::Garbled),
            None => Ok(reply),
        }
    }

    /// Осматривает сервер и говорит, что будет сделано. Ничего не меняет.
    pub async fn plan(&mut self, world: &impl World, cancel: &Cancel) -> Result<ServerPlan, Fail> {
        world.progress(ServerProgress { step: ServerStep::Inspect, percent: None });
        let facts = reply::facts(&cancel.guard(self.script("inspect", QUICK, &mut |_| {})).await?)?;
        let decision = reply::decide(&facts)?;
        let asking = format!("country {}", world.trace_urls().join(" "));
        let answers: Vec<Answer> = cancel
            .guard(self.script(&asking, QUICK, &mut |_| {}))
            .await?
            .countries()
            .filter_map(country::code)
            .map(|country| Answer { ai: true, from: String::new(), country, ip: String::new() })
            .collect();
        let country = match country::judge(&answers) {
            Verdict::Blocked(code) => return Err(Fail::BlockedCountry(code)),
            Verdict::Allowed(code) => code,
            Verdict::Silent => String::new(),
        };
        let mut notes = decision.notes.clone();
        if country.is_empty() {
            notes.push(NO_COUNTRY.into());
        }
        let plan = ServerPlan {
            fingerprint: self.fingerprint().to_string(),
            system: facts.system.clone(),
            country,
            port: decision.port,
            installed: decision.installed,
            notes,
        };
        self.plan = Some((facts, decision));
        Ok(plan)
    }

    /// Ставит по показанному плану и проверяет прокси отсюда.
    pub async fn install(&mut self, world: &impl World, cancel: &Cancel) -> Result<Outcome, Fail> {
        let (facts, decision) = self.plan.as_ref().ok_or(Fail::Closed)?;
        let (url, sha) = world.archive(facts.arch.ok_or(Fail::Unsupported)?);
        let mut args = format!("install {} {SNI} {url} {sha}", decision.port);
        if cancel.is_cancelled() {
            return Err(Fail::Cancelled);
        }
        let mut answer = self.run_install(world, &args).await;
        if answer.as_ref().err() == Some(&Fail::Download) {
            self.upload_archive(world, &url, &sha, cancel).await?;
            args = format!("{args} {}/sb.tgz", self.dir);
            answer = self.run_install(world, &args).await;
        }
        let reply = match answer {
            Err(_) if cancel.is_cancelled() => return Err(Fail::Cancelled),
            answer => answer?,
        };
        if !reply.done() {
            return Err(Fail::Garbled);
        }
        self.installed = Some((reply::client(&reply)?, !reply.already()));
        self.check(world, cancel).await
    }

    /// Установка не прерывается: сценарий доходит до конца сам, а отменённое убирается после.
    async fn run_install(&self, world: &impl World, args: &str) -> Result<Reply, Fail> {
        // шаги называет только сценарий: объявленный заранее «Устанавливаем» отступал бы назад к скачиванию
        let step = |step| world.progress(ServerProgress { step, percent: None });
        let mut on_line = |line: &str| match line.strip_prefix("AR:step=") {
            Some("download") => step(ServerStep::Download),
            Some(_) => step(ServerStep::Install),
            None => {}
        };
        self.script(args, INSTALL, &mut on_line).await
    }

    async fn upload_archive(&self, world: &impl World, url: &str, sha: &str, cancel: &Cancel) -> Result<(), Fail> {
        world.progress(ServerProgress { step: ServerStep::Download, percent: None });
        let archive = cancel.guard(world.download(url)).await?;
        let sum: String = Sha256::digest(&archive).iter().map(|b| format!("{b:02x}")).collect();
        if sum != sha {
            return Err(Fail::Checksum);
        }
        let mut shown = 0;
        let mut progress = |sent: usize| {
            let percent = (sent * 100 / archive.len().max(1)) as u8;
            if percent != shown {
                shown = percent;
                world.progress(ServerProgress { step: ServerStep::Download, percent: Some(percent) });
            }
        };
        cancel.guard(self.ssh.upload(&format!("{}/sb.tgz", self.dir), &archive, &mut progress)).await
    }

    /// Проверяет установленный прокси с этого компьютера. Отменённое и негодное из поставленного сейчас убирается.
    pub async fn check(&mut self, world: &impl World, cancel: &Cancel) -> Result<Outcome, Fail> {
        let (client, fresh) = self.installed.clone().ok_or(Fail::Closed)?;
        let checked = cancel.guard(async {
            world.progress(ServerProgress { step: ServerStep::Check, percent: None });
            let [reality, hysteria] = candidates(&self.login.host, &client);
            // по очереди: несколько рукопожатий разом провайдеры замечают
            Ok([world.check(&reality).await?, world.check(&hysteria).await?])
        });
        let health = match checked.await {
            Err(Fail::Cancelled) => {
                if fresh {
                    self.remove(world).await?;
                }
                return Err(Fail::Cancelled);
            }
            health => health?,
        };
        match verdict(&health) {
            Ok(Some(works)) => {
                let links = links(&self.login.host, &client).into_iter().zip(works);
                Ok(Outcome::Works(links.map(|(url, works)| Link { url, works }).collect()))
            }
            Ok(None) if health == [Health::Silent, Health::Silent] => Ok(Outcome::PortClosed(client.port)),
            Ok(None) => Ok(Outcome::Slowed),
            Err(bad) => {
                // открытый всем прокси убирается в любом случае, из неподходящей страны — только поставленный сейчас
                if fresh || bad == Fail::OpenProxy {
                    self.remove(world).await?;
                }
                Err(bad)
            }
        }
    }

    /// Убирает с сервера своё. `false` — своего там уже не было.
    pub async fn remove(&mut self, world: &impl World) -> Result<bool, Fail> {
        world.progress(ServerProgress { step: ServerStep::Remove, percent: None });
        let removed = match self.script("remove", INSTALL, &mut |_| {}).await {
            Ok(reply) if reply.removed() => true,
            Ok(_) => return Err(Fail::RemoveFailed),
            Err(Fail::NotInstalled) => false,
            Err(e) => return Err(e),
        };
        (self.installed, self.plan) = (None, None);
        Ok(removed)
    }

    /// Убирает временную папку и закрывает соединение.
    pub async fn close(self) {
        // своя папка пользователя, права администратора не нужны
        let _ = say(&self.ssh, &format!("rm -rf {}", self.dir), &[]).await;
        self.ssh.close().await;
    }
}
