//! Весь путь настройки против SSH-сервера в этом же процессе: машина понарошку отвечает на те же команды,
//! что и настоящая, и отказывает на любом шаге по заказу. Проверяется, чем это кончилось и что убрано.

use super::reply::tests::client_lines;
use super::*;
use crate::lock;
use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, HashAlg, PrivateKey};
use russh::server::{self, Auth as Reply_, Msg, Session};
use russh::{Channel, ChannelId, MethodKind, MethodSet};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::net::{TcpListener, TcpStream};

const PASSWORD: &str = "correct-horse-7";
const NEW_PASSWORD: &str = "Better-Horse-42!";
const DIR: &str = "/tmp/airoute.abcDEF1234";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sudo {
    Root,
    Free,
    Password,
    Forbidden,
}

/// Где машина обрывает связь, не ответив.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Drop_ {
    Never,
    Hello,
    Mktemp,
    Upload,
    Inspect,
    Country,
    Install,
    Remove,
}

struct State {
    password: String,
    expired: bool,
    weak_is_rejected: bool,
    sudo: Sudo,
    methods: Vec<MethodKind>,
    second_factor: bool,
    key: Option<String>,
    drop_at: Drop_,
    facts: String,
    country: &'static str,
    /// Чем сценарий установки и уборки отвечает вместо успеха; `download` — только без присланного архива.
    install_error: Option<&'static str>,
    remove_error: Option<&'static str>,
    upload_short: bool,
    installed: bool,
    /// Всё, что машина видела: команды и то, что пришло им на вход.
    commands: Vec<String>,
    inputs: Vec<(String, Vec<u8>)>,
    auth_attempts: usize,
}

impl Default for State {
    fn default() -> State {
        State {
            password: PASSWORD.into(),
            expired: false,
            weak_is_rejected: false,
            sudo: Sudo::Root,
            methods: vec![MethodKind::Password, MethodKind::PublicKey],
            second_factor: false,
            key: None,
            drop_at: Drop_::Never,
            facts: "AR:os=debian\nAR:os_ver=12\nAR:arch=amd64\nAR:init=systemd\nAR:mem_mb=960\nAR:disk_mb=8000\nAR:firewall=none".into(),
            country: "DE",
            install_error: None,
            remove_error: None,
            upload_short: false,
            installed: false,
            commands: vec![],
            inputs: vec![],
            auth_attempts: 0,
        }
    }
}

type Machine = Arc<Mutex<State>>;

struct Answer_ {
    out: String,
    err: &'static str,
    code: u32,
}

fn ok(out: impl Into<String>) -> Option<Answer_> {
    Some(Answer_ { out: out.into(), err: "", code: 0 })
}

fn failed(out: impl Into<String>) -> Option<Answer_> {
    Some(Answer_ { out: out.into(), err: "", code: 1 })
}

/// Что машина отвечает на команду; `None` — связь оборвалась.
fn run(s: &mut State, command: &str, input: &[u8]) -> Option<Answer_> {
    let drops = |at: Drop_| s.drop_at == at;
    if command.ends_with("echo AR:uid=$(id -u)'") {
        if drops(Drop_::Hello) {
            return None;
        }
        if s.expired {
            let err = "WARNING: Your password has expired.\nPassword change required but no TTY available.\n";
            return Some(Answer_ { out: String::new(), err, code: 1 });
        }
        if command.starts_with("sudo -S") {
            let given = input == format!("{}\n", s.password).as_bytes();
            return if s.sudo == Sudo::Password && given { ok("AR:uid=0\n") } else { failed("") };
        }
        return ok(if s.sudo == Sudo::Root { "AR:uid=0\n" } else { "AR:uid=1000\n" });
    }
    if command == "sudo -n true" {
        return if s.sudo == Sudo::Free { ok("") } else { failed("") };
    }
    if command.contains("mktemp") {
        return if drops(Drop_::Mktemp) { None } else { ok(format!("{DIR}\n")) };
    }
    if command.contains("cat > ") {
        let cut = usize::from(s.upload_short);
        return if drops(Drop_::Upload) { None } else { ok(format!("{}\n", input.len() - cut)) };
    }
    if command.starts_with("rm -rf") {
        return ok("");
    }
    let (_, args) = command.split_once("setup.sh ")?;
    // сценарий идёт только с правами администратора
    let elevated = match s.sudo {
        Sudo::Root => command.starts_with("sh "),
        Sudo::Free => command.starts_with("sudo -n sh "),
        Sudo::Password => command.starts_with("sudo -S -k -p '' sh ") && input == format!("{}\n", s.password).as_bytes(),
        Sudo::Forbidden => false,
    };
    assert!(elevated, "{command}");
    match args.split(' ').next()? {
        "inspect" if drops(Drop_::Inspect) => None,
        "inspect" => {
            let installed = if s.installed { "AR:installed=complete\nAR:installed_port=443\n" } else { "" };
            ok(format!("{installed}{}\nAR:end=1\n", s.facts))
        }
        "country" if drops(Drop_::Country) => None,
        "country" => ok(format!("AR:country={}\nAR:country=\nAR:end=1\n", s.country)),
        "install" => {
            if drops(Drop_::Install) {
                // установка на сервере при этом доходит до конца
                s.installed = true;
                return None;
            }
            let uploaded = args.ends_with("/sb.tgz");
            match s.install_error {
                Some("download") if uploaded => {}
                Some(code) => return failed(format!("AR:step=download\nAR:error={code}\nAR:rollback=1\n")),
                None => {}
            }
            let fresh = if uploaded { "AR:step=unpack\nAR:step=user\n" } else { "AR:step=download\nAR:step=user\n" };
            let already = if s.installed { "AR:step=service\nAR:already=1\n" } else { fresh };
            s.installed = true;
            ok(format!("{already}{}\nAR:done=1\n", client_lines(&certificate())))
        }
        "remove" if drops(Drop_::Remove) => None,
        "remove" => match s.remove_error {
            Some(code) => failed(format!("AR:error={code}\n")),
            None if !s.installed => failed("AR:error=not_installed\n"),
            None => {
                s.installed = false;
                ok("AR:removed=1\n")
            }
        },
        other => panic!("неизвестная команда {other}"),
    }
}

/// Настоящий сертификат от sing-box (`generate tls-keypair dl.google.com`): из него берётся отпечаток ключа.
fn certificate() -> String {
    let pem = include_str!("test_cert.pem");
    pem.lines().filter(|l| !l.starts_with("-----")).collect()
}

struct Handler_ {
    machine: Machine,
    channels: HashMap<ChannelId, (String, Vec<u8>, bool)>,
}

impl server::Handler for Handler_ {
    type Error = russh::Error;

    async fn auth_password(&mut self, _: &str, password: &str) -> Result<Reply_, Self::Error> {
        let mut s = lock(&self.machine);
        s.auth_attempts += 1;
        Ok(if password == s.password { Reply_::Accept } else { Reply_::reject() })
    }

    async fn auth_keyboard_interactive<'a>(&'a mut self, _: &str, _: &str, response: Option<server::Response<'a>>) -> Result<Reply_, Self::Error> {
        let s = lock(&self.machine);
        let ask = |question: &'static str, echo| Reply_::Partial { name: Cow::Borrowed(""), instructions: Cow::Borrowed(""), prompts: Cow::Owned(vec![(Cow::Borrowed(question), echo)]) };
        Ok(match response {
            None if s.second_factor => ask("Verification code: ", true),
            None => ask("Password: ", false),
            Some(mut answers) => {
                if answers.next().is_some_and(|a| a == s.password.as_bytes()) {
                    Reply_::Accept
                } else {
                    Reply_::reject()
                }
            }
        })
    }

    async fn auth_publickey(&mut self, _: &str, key: server::VerifiedPublicKey<'_>) -> Result<Reply_, Self::Error> {
        let known = lock(&self.machine).key.clone();
        let offered = Some(key.public_key.fingerprint(HashAlg::Sha256).to_string());
        Ok(if known == offered { Reply_::Accept } else { Reply_::reject() })
    }

    async fn channel_open_session(&mut self, channel: Channel<Msg>, reply: server::ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), Default::default());
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(&mut self, channel: ChannelId, _: &str, _: u32, _: u32, _: u32, _: u32, _: &[(russh::Pty, u32)], session: &mut Session) -> Result<(), Self::Error> {
        self.channels.entry(channel).or_default().2 = true;
        session.channel_success(channel)
    }

    async fn exec_request(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        let command = String::from_utf8_lossy(data).into_owned();
        lock(&self.machine).commands.push(command.clone());
        let state = self.channels.entry(channel).or_default();
        state.0 = command;
        session.channel_success(channel)?;
        if state.2 {
            session.data(channel, "WARNING: Your password has expired.\r\n(current) UNIX password: ")?;
        }
        Ok(())
    }

    async fn data(&mut self, channel: ChannelId, data: &[u8], session: &mut Session) -> Result<(), Self::Error> {
        let Some((command, input, pty)) = self.channels.get_mut(&channel) else { return Ok(()) };
        input.extend_from_slice(data);
        if !*pty {
            return Ok(());
        }
        let _ = command;
        let typed: Vec<String> = String::from_utf8_lossy(input).split_terminator('\n').map(str::to_string).collect();
        let mut s = lock(&self.machine);
        match typed.as_slice() {
            [old] if *old == s.password => session.data(channel, "\r\nNew password: ")?,
            [_] => session.data(channel, "\r\npasswd: Authentication token manipulation error\r\n(current) UNIX password: ")?,
            [_, _, ..] if s.weak_is_rejected => session.data(channel, "\r\nBAD PASSWORD: too simple\r\nNew password: ")?,
            [_, _] => session.data(channel, "\r\nRetype new password: ")?,
            [_, new, again] if new == again => {
                (s.password, s.expired) = (new.clone(), false);
                finish(session, channel, 1)?;
            }
            _ => session.data(channel, "\r\nBAD PASSWORD: too simple\r\nNew password: ")?,
        }
        Ok(())
    }

    async fn channel_eof(&mut self, channel: ChannelId, session: &mut Session) -> Result<(), Self::Error> {
        let Some((command, input, false)) = self.channels.remove(&channel) else { return Ok(()) };
        let answer = {
            let mut s = lock(&self.machine);
            s.inputs.push((command.clone(), input.clone()));
            run(&mut s, &command, &input)
        };
        match answer {
            Some(answer) => {
                session.data(channel, answer.out)?;
                if !answer.err.is_empty() {
                    session.extended_data(channel, 1, answer.err)?;
                }
                finish(session, channel, answer.code)
            }
            None => Err(russh::Error::Disconnect),
        }
    }
}

fn finish(session: &mut Session, channel: ChannelId, code: u32) -> Result<(), russh::Error> {
    session.exit_status_request(channel, code)?;
    session.eof(channel)?;
    session.close(channel)
}

/// Машина на 127.0.0.1 и её порт.
async fn machine(state: State) -> (Machine, u16) {
    let methods = MethodSet::from(state.methods.as_slice());
    let machine = Arc::new(Mutex::new(state));
    let mut config = server::Config::default();
    config.methods = methods;
    config.auth_rejection_time = Duration::from_millis(1);
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.keys = vec![PrivateKey::random(&mut russh::keys::key::safe_rng(), Algorithm::Ed25519).unwrap()];
    let config = Arc::new(config);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shared = machine.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let handler = Handler_ { machine: shared.clone(), channels: HashMap::new() };
            let config = config.clone();
            tokio::spawn(async move {
                if let Ok(running) = server::run_stream(config, stream, handler).await {
                    let _ = running.await;
                }
            });
        }
    });
    (machine, port)
}

/// Мир вокруг: что отвечает проверка прокси, что скачивается, где нажимают «Отмена».
struct Outside {
    health: Mutex<Vec<Health>>,
    checked: Mutex<Vec<String>>,
    archive: Option<&'static [u8]>,
    tunnel: Option<u16>,
    cancel_at: Option<ServerStep>,
    cancel: Cancel,
    steps: Mutex<Vec<(ServerStep, Option<u8>)>>,
}

impl Default for Outside {
    fn default() -> Outside {
        Outside {
            health: Mutex::new(vec![good(), good()]),
            checked: Default::default(),
            archive: Some(b"archive"),
            tunnel: None,
            cancel_at: None,
            cancel: Cancel::default(),
            steps: Default::default(),
        }
    }
}

fn good() -> Health {
    Health::Good(Verdict::Allowed("DE".into()))
}

impl World for Outside {
    fn progress(&self, p: ServerProgress) {
        lock(&self.steps).push((p.step, p.percent));
        if self.cancel_at == Some(p.step) {
            self.cancel.cancel();
        }
    }

    async fn tunnel(&self, _: &str, _: u16) -> Option<Box<dyn Stream>> {
        let stream = TcpStream::connect(("127.0.0.1", self.tunnel?)).await.ok()?;
        Some(Box::new(stream))
    }

    async fn download(&self, _: &str) -> Result<Vec<u8>, Fail> {
        self.archive.map(<[u8]>::to_vec).ok_or(Fail::Download)
    }

    async fn check(&self, candidate: &Candidate) -> Result<Health, Fail> {
        lock(&self.checked).push(candidate.url.clone());
        Ok(lock(&self.health).remove(0))
    }

    fn trace_urls(&self) -> Vec<String> {
        vec!["https://example.test/cdn-cgi/trace".into()]
    }

    fn archive(&self, _: &str) -> (String, String) {
        let sum = Sha256::digest(b"archive").iter().map(|b| format!("{b:02x}")).collect();
        ("https://example.test/sing-box-1-linux-amd64-musl.tar.gz".into(), sum)
    }
}

fn login(port: u16, password: &str) -> Login {
    let auth = ServerAuth::Password(password.into());
    Login::new(ServerLogin { host: "127.0.0.1".into(), port, user: "root".into(), auth }).unwrap()
}

async fn entered(world: &Outside, login: Login, trusted: Option<&str>) -> Result<Box<Server>, Fail> {
    match open(world, login, trusted, &world.cancel).await? {
        Opened::Open(server) => Ok(server),
        Opened::Expired { .. } => panic!("пароль не должен быть просроченным"),
    }
}

/// Вход, осмотр и установка одним вызовом.
async fn set_up(world: &Outside, port: u16) -> (Box<Server>, Result<Outcome, Fail>) {
    let mut server = entered(world, login(port, PASSWORD), None).await.unwrap();
    server.plan(world, &world.cancel).await.unwrap();
    let done = server.install(world, &world.cancel).await;
    (server, done)
}

fn ran(machine: &Machine, part: &str) -> usize {
    lock(machine).commands.iter().filter(|c| c.contains(part)).count()
}

/// Пароль не бывает ни в команде, ни во входе чего-либо, кроме sudo.
fn password_stayed_off_command_lines(machine: &Machine) {
    let s = lock(machine);
    for command in &s.commands {
        assert!(!command.contains(PASSWORD), "{command}");
    }
    for (command, input) in &s.inputs {
        let carries = String::from_utf8_lossy(input).contains(PASSWORD);
        assert!(!carries || command.starts_with("sudo -S "), "{command}");
    }
}

fn outcome(done: &Result<Outcome, Fail>) -> String {
    match done {
        Ok(Outcome::Works(links)) => format!("works {}", links.iter().map(|l| if l.works { "+" } else { "-" }).collect::<String>()),
        Ok(Outcome::PortClosed(port)) => format!("closed {port}"),
        Ok(Outcome::Slowed) => "slowed".into(),
        Err(e) => format!("{e:?}"),
    }
}

#[tokio::test]
async fn the_whole_way_plans_installs_checks_and_cleans_up() {
    let (machine, port) = machine(State::default()).await;
    let world = Outside::default();
    let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
    let plan = server.plan(&world, &world.cancel).await.unwrap();
    assert_eq!((plan.system.as_str(), plan.country.as_str(), plan.port, plan.installed), ("Debian 12", "DE", 443, false));
    assert!(plan.fingerprint.starts_with("SHA256:"), "{}", plan.fingerprint);
    // до кнопки на сервере ничего не ставится
    assert_eq!(ran(&machine, "setup.sh install"), 0);
    let Ok(Outcome::Works(links)) = server.install(&world, &world.cancel).await else { panic!("не установилось") };
    assert!(links[0].url.starts_with("vless://bf000d23-0752-40b4-affe-68f7707a9661@127.0.0.1:443?type=tcp&security=reality"));
    assert!(links[0].url.contains("&sni=dl.google.com&fp=firefox&flow=xtls-rprx-vision"));
    assert!(links[1].url.starts_with("hysteria2://") && links[1].url.contains("obfs=salamander"), "{}", links[1].url);
    // обе ссылки программа понимает, а у запасной закреплён открытый ключ сертификата (значение посчитано openssl)
    let outbound = |url: &str| crate::proxy::parse_link(url).unwrap().unwrap().outbound;
    assert_eq!(outbound(&links[0].url)["tls"]["reality"]["short_id"], "0123456789abcdef");
    let hysteria = outbound(&links[1].url);
    assert_eq!(hysteria["tls"]["certificate_public_key_sha256"][0], "paP+FJj6tGSEGwgwdE5Q8oU5yz+vimG+R/N07anCoQw=");
    assert_eq!((hysteria["password"].as_str(), hysteria["obfs"]["password"].as_str()), (Some("a".repeat(32).as_str()), Some("b".repeat(32).as_str())));
    // сперва основной, потом запасной, по очереди
    assert_eq!(lock(&world.checked).iter().map(|u| &u[..5]).collect::<Vec<_>>(), ["vless", "hyste"]);
    let steps: Vec<ServerStep> = lock(&world.steps).iter().map(|s| s.0).collect();
    use ServerStep::*;
    assert_eq!(steps, [Connect, Inspect, Download, Install, Check]);
    server.close().await;
    assert_eq!(lock(&machine).commands.last().unwrap(), &format!("rm -rf {DIR}"));
    password_stayed_off_command_lines(&machine);
}

#[tokio::test]
async fn a_server_that_cannot_be_reached_is_tried_through_the_proxy_once() {
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let world = Outside::default();
    assert_eq!(entered(&world, login(free, PASSWORD), None).await.err(), Some(Fail::Unreachable));
    let (_machine, port) = machine(State::default()).await;
    let world = Outside { tunnel: Some(port), ..Default::default() };
    assert!(entered(&world, login(free, PASSWORD), None).await.is_ok());
}

#[tokio::test]
async fn a_changed_host_key_stops_before_the_password_is_sent() {
    let (machine, port) = machine(State::default()).await;
    let world = Outside::default();
    let Err(Fail::HostKeyChanged(now)) = entered(&world, login(port, PASSWORD), Some("SHA256:прежний")).await else { panic!("ключ не проверен") };
    let seen = {
        let s = lock(&machine);
        (s.auth_attempts, s.commands.len())
    };
    assert_eq!(seen, (0, 0));
    // принятый человеком отпечаток пускает
    assert!(entered(&world, login(port, PASSWORD), Some(&now)).await.is_ok());
}

#[tokio::test]
async fn password_logins() {
    let kbd = || vec![MethodKind::KeyboardInteractive];
    for (state, password, want) in [
        (State::default(), PASSWORD, None),
        (State::default(), "wrong", Some(Fail::AuthFailed)),
        (State { methods: kbd(), ..Default::default() }, PASSWORD, None),
        (State { methods: kbd(), ..Default::default() }, "wrong", Some(Fail::AuthFailed)),
        (State { methods: kbd(), second_factor: true, ..Default::default() }, PASSWORD, Some(Fail::Prompt)),
        (State { methods: vec![MethodKind::PublicKey], ..Default::default() }, PASSWORD, Some(Fail::KeyOnly)),
        (State { drop_at: Drop_::Hello, ..Default::default() }, PASSWORD, Some(Fail::Interrupted)),
        (State { drop_at: Drop_::Mktemp, ..Default::default() }, PASSWORD, Some(Fail::Interrupted)),
        (State { drop_at: Drop_::Upload, ..Default::default() }, PASSWORD, Some(Fail::Interrupted)),
        (State { upload_short: true, ..Default::default() }, PASSWORD, Some(Fail::Checksum)),
    ] {
        let (_machine, port) = machine(state).await;
        let world = Outside::default();
        assert_eq!(entered(&world, login(port, password), None).await.err(), want);
    }
}

#[tokio::test]
async fn key_logins() {
    let dir = tempfile::tempdir().unwrap();
    let mut rng = russh::keys::key::safe_rng();
    let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    };
    let plain = write("plain", &key.to_openssh(LineEnding::LF).unwrap());
    let locked = write("locked", &key.encrypt(&mut rng, "phrase").unwrap().to_openssh(LineEnding::LF).unwrap());
    let other = write("other", &PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap().to_openssh(LineEnding::LF).unwrap());
    let garbage = write("garbage", "не ключ");
    let putty = write("putty.ppk", "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: aes256-cbc\n");
    let known = Some(key.public_key().fingerprint(HashAlg::Sha256).to_string());
    for (path, passphrase, want) in [
        (&plain, "", None),
        (&locked, "phrase", None),
        (&locked, "", Some(Fail::KeyLocked)),
        (&locked, "not it", Some(Fail::Passphrase)),
        (&putty, "", Some(Fail::KeyLocked)),
        (&garbage, "", Some(Fail::KeyBad)),
        (&format!("{plain}-нет"), "", Some(Fail::KeyBad)),
        (&other, "", Some(Fail::KeyRejected)),
    ] {
        let (_machine, port) = machine(State { key: known.clone(), ..Default::default() }).await;
        let auth = ServerAuth::Key { path: path.clone(), passphrase: passphrase.into() };
        let login = Login::new(ServerLogin { host: "127.0.0.1".into(), port, user: "root".into(), auth }).unwrap();
        let world = Outside::default();
        assert_eq!(entered(&world, login, None).await.err(), want, "{path} {passphrase}");
    }
}

#[tokio::test]
async fn an_expired_password_is_changed_and_the_way_goes_on() {
    let (machine, port) = machine(State { expired: true, ..Default::default() }).await;
    let world = Outside::default();
    let Ok(Opened::Expired { login, fingerprint }) = open(&world, login(port, PASSWORD), None, &world.cancel).await else { panic!("срок не замечен") };
    let new = |p: &str| Zeroizing::new(p.to_string());
    for bad in ["short", PASSWORD, "пароль-по-русски"] {
        let got = change_password(&world, &login, &fingerprint, new(bad), &world.cancel).await;
        assert!(matches!(got, Err(Fail::Input(_))), "{bad}");
    }
    let got = change_password(&world, &login, &fingerprint, new(NEW_PASSWORD), &world.cancel).await;
    let Ok(Opened::Open(mut server)) = got else { panic!("пароль не сменился") };
    assert_eq!(lock(&machine).password, NEW_PASSWORD);
    assert!(server.plan(&world, &world.cancel).await.is_ok());
    assert_eq!(ran(&machine, NEW_PASSWORD) + ran(&machine, PASSWORD), 0);
}

#[tokio::test]
async fn a_rejected_new_password_leaves_the_old_one() {
    let (machine, port) = machine(State { expired: true, weak_is_rejected: true, ..Default::default() }).await;
    let world = Outside::default();
    let Ok(Opened::Expired { login, fingerprint }) = open(&world, login(port, PASSWORD), None, &world.cancel).await else { panic!() };
    let got = change_password(&world, &login, &fingerprint, Zeroizing::new(NEW_PASSWORD.into()), &world.cancel).await;
    assert_eq!(got.err(), Some(Fail::WeakPassword));
    assert_eq!(lock(&machine).password, PASSWORD);
}

#[tokio::test]
async fn rights_and_how_the_script_gets_them() {
    for (sudo, want) in [(Sudo::Root, None), (Sudo::Free, None), (Sudo::Password, None), (Sudo::Forbidden, Some(Fail::NoAdmin))] {
        let (machine, port) = machine(State { sudo, ..Default::default() }).await;
        let world = Outside::default();
        match entered(&world, login(port, PASSWORD), None).await {
            Ok(mut server) => {
                assert_eq!(want, None, "{sudo:?}");
                server.plan(&world, &world.cancel).await.unwrap();
                server.install(&world, &world.cancel).await.unwrap();
                server.remove(&world).await.unwrap();
            }
            Err(e) => assert_eq!(Some(e), want, "{sudo:?}"),
        }
        password_stayed_off_command_lines(&machine);
        // пароль без нужды не отправляется вовсе
        let sent = lock(&machine).inputs.iter().any(|(c, _)| c.starts_with("sudo -S"));
        assert_eq!(sent, matches!(sudo, Sudo::Password | Sudo::Forbidden), "{sudo:?}");
    }
}

#[tokio::test]
async fn nothing_is_installed_when_the_inspection_says_no() {
    let base = State::default().facts;
    for (state, want) in [
        (State { drop_at: Drop_::Inspect, ..Default::default() }, Fail::Interrupted),
        (State { drop_at: Drop_::Country, ..Default::default() }, Fail::Interrupted),
        (State { facts: "Last login: today".into(), ..Default::default() }, Fail::Unsupported),
        (State { facts: format!("AR:mem_mb=64\n{base}"), ..Default::default() }, Fail::LowMemory),
        (State { facts: format!("AR:busy443=a\nAR:busy8443=b\n{base}"), ..Default::default() }, Fail::PortsBusy),
        (State { country: "RU", ..Default::default() }, Fail::BlockedCountry("RU".into())),
    ] {
        let (machine, port) = machine(state).await;
        let world = Outside::default();
        let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
        assert_eq!(server.plan(&world, &world.cancel).await.err(), Some(want.clone()), "{want:?}");
        assert_eq!(server.install(&world, &world.cancel).await.err(), Some(Fail::Closed));
        assert_eq!(ran(&machine, "setup.sh install"), 0);
    }
}

#[tokio::test]
async fn a_failed_step_of_the_script_is_told_and_nothing_is_checked() {
    for (code, want) in [
        ("need_root", Fail::NoAdmin),
        ("busy", Fail::Busy),
        ("dir_taken", Fail::DirTaken),
        ("port_busy", Fail::PortTaken(443)),
        ("read_only", Fail::ReadOnly),
        ("no_space", Fail::NoSpace),
        ("checksum", Fail::Checksum),
        ("unpack", Fail::Checksum),
        ("binary", Fail::Unsupported),
        ("user", Fail::Service),
        ("keys", Fail::Service),
        ("config", Fail::Service),
        ("service", Fail::Service),
        ("firewall", Fail::Firewall),
        ("not_listening", Fail::Service),
        ("broken", Fail::Broken),
    ] {
        let (machine, port) = machine(State { install_error: Some(code), ..Default::default() }).await;
        let world = Outside::default();
        let (_server, done) = set_up(&world, port).await;
        assert_eq!(done.err(), Some(want), "{code}");
        // сделанное откатил сам сценарий
        assert!(lock(&world.checked).is_empty() && ran(&machine, "setup.sh remove") == 0, "{code}");
    }
}

/// Было: «Всё, что успели поставить, убрано», хотя прежняя установка никуда не делась и каждый повтор падал так же.
#[tokio::test]
async fn an_install_that_does_not_start_is_not_said_to_be_removed() {
    let (machine, port) = machine(State { installed: true, install_error: Some("broken"), ..Default::default() }).await;
    let (_server, done) = set_up(&Outside::default(), port).await;
    let text = done.err().expect("неудача").to_string();
    assert!(!text.contains("убрано") && text.contains("Уберите его с сервера"), "{text}");
    assert_eq!(ran(&machine, "setup.sh remove"), 0);
}

#[tokio::test]
async fn a_server_that_cannot_download_gets_the_archive_from_here() {
    let server_cannot = || State { install_error: Some("download"), ..Default::default() };
    let (machine, port) = machine(server_cannot()).await;
    let world = Outside::default();
    let (_server, done) = set_up(&world, port).await;
    assert_eq!(outcome(&done), "works ++");
    assert_eq!((ran(&machine, "setup.sh install"), ran(&machine, "cat > /tmp/airoute.abcDEF1234/sb.tgz")), (2, 1));
    assert!(lock(&world.steps).contains(&(ServerStep::Download, Some(100))));
    // сервер не скачал и архив пошёл отсюда: шаги на экране всё равно идут только вперёд
    use ServerStep::*;
    let order = |step| [Connect, Inspect, Download, Install, Check].iter().position(|s| *s == step);
    let steps = lock(&world.steps).clone();
    assert!(steps.iter().map(|s| order(s.0)).is_sorted(), "{steps:?}");

    for (archive, state, want) in [
        (None, server_cannot(), Fail::Download),
        (Some(&b"damaged"[..]), server_cannot(), Fail::Checksum),
    ] {
        let (machine, port) = self::machine(state).await;
        let world = Outside { archive, ..Default::default() };
        let (_server, done) = set_up(&world, port).await;
        assert_eq!(done.err(), Some(want));
        assert_eq!((ran(&machine, "setup.sh install"), ran(&machine, "sb.tgz")), (1, 0));
    }

    // передача архива оборвалась или дошла не вся
    for short in [true, false] {
        let (machine, port) = self::machine(server_cannot()).await;
        let world = Outside::default();
        let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
        server.plan(&world, &world.cancel).await.unwrap();
        {
            let mut s = lock(&machine);
            if short {
                s.upload_short = true;
            } else {
                s.drop_at = Drop_::Upload;
            }
        }
        let want = if short { Fail::Checksum } else { Fail::Interrupted };
        assert_eq!(server.install(&world, &world.cancel).await.err(), Some(want));
        assert_eq!(ran(&machine, "setup.sh install"), 1);
    }
}

#[tokio::test]
async fn a_connection_lost_during_the_install_is_safe_to_repeat() {
    let (machine, port) = machine(State { drop_at: Drop_::Install, ..Default::default() }).await;
    let world = Outside::default();
    let (_server, done) = set_up(&world, port).await;
    assert_eq!(done.err(), Some(Fail::Interrupted));
    lock(&machine).drop_at = Drop_::Never;
    let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
    assert!(server.plan(&world, &world.cancel).await.unwrap().installed);
    assert_eq!(outcome(&server.install(&world, &world.cancel).await), "works ++");
}

#[tokio::test]
async fn what_the_two_checks_mean() {
    use Health::{Open, Silent, Stalled};
    let blocked = || Health::Good(Verdict::Blocked("RU".into()));
    let silent_country = || Health::Good(Verdict::Silent);
    for (health, want, removed) in [
        ([good(), good()], "works ++", 0),
        ([good(), Silent], "works +-", 0),
        ([Stalled, good()], "works -+", 0),
        ([silent_country(), Stalled], "works +-", 0),
        ([Silent, Silent], "closed 443", 0),
        ([Stalled, Silent], "slowed", 0),
        ([Silent, Stalled], "slowed", 0),
        ([Open, good()], "OpenProxy", 1),
        ([good(), blocked()], "BlockedCountry(\"RU\")", 1),
    ] {
        let (machine, port) = machine(State::default()).await;
        let world = Outside { health: Mutex::new(health.to_vec()), ..Default::default() };
        let (_server, done) = set_up(&world, port).await;
        assert_eq!(outcome(&done), want, "{health:?}");
        assert_eq!(ran(&machine, "setup.sh remove"), removed, "{health:?}");
    }
}

#[tokio::test]
async fn a_closed_port_is_checked_again_after_it_is_opened() {
    let (_machine, port) = machine(State::default()).await;
    let health = vec![Health::Silent, Health::Silent, good(), good()];
    let world = Outside { health: Mutex::new(health), ..Default::default() };
    let (mut server, done) = set_up(&world, port).await;
    assert_eq!(outcome(&done), "closed 443");
    assert_eq!(outcome(&server.check(&world, &world.cancel).await), "works ++");
}

#[tokio::test]
async fn a_found_install_can_be_removed_right_from_the_plan() {
    for found in [true, false] {
        let (machine, port) = machine(State { installed: found, ..Default::default() }).await;
        let world = Outside::default();
        let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
        assert!(!server.installed());
        assert_eq!(server.plan(&world, &world.cancel).await.unwrap().installed, found);
        assert_eq!(server.installed(), found);
        if found {
            assert_eq!(server.remove(&world).await, Ok(true));
            assert!(!server.installed());
            assert_eq!((ran(&machine, "setup.sh remove"), ran(&machine, "setup.sh install")), (1, 0));
        }
    }
}

#[tokio::test]
async fn an_unknown_country_is_said_in_the_plan() {
    for (country, told) in [("DE", false), ("", true)] {
        let (_machine, port) = machine(State { country, ..Default::default() }).await;
        let world = Outside::default();
        let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
        let plan = server.plan(&world, &world.cancel).await.unwrap();
        assert_eq!(plan.notes.iter().any(|note| note.starts_with("Страну сервера узнать не удалось")), told, "{:?}", plan.notes);
    }
}

#[tokio::test]
async fn an_install_that_was_there_before_is_not_removed_for_a_bad_country() {
    let (machine, port) = machine(State { installed: true, ..Default::default() }).await;
    let health = vec![Health::Good(Verdict::Blocked("CN".into())), good()];
    let world = Outside { health: Mutex::new(health), ..Default::default() };
    let (_server, done) = set_up(&world, port).await;
    assert_eq!(done.err(), Some(Fail::BlockedCountry("CN".into())));
    assert_eq!(ran(&machine, "setup.sh remove"), 0);
}

#[tokio::test]
async fn cancel_stops_every_stage_and_takes_back_what_this_run_installed() {
    use ServerStep::*;
    for (at, installed_before, scripts, removes) in [
        (Connect, false, 0, 0),
        (Inspect, false, 0, 0),
        // сценарий установки доходит до конца, потом всё убирается
        (Install, false, 1, 1),
        (Check, false, 1, 1),
        (Install, true, 1, 0),
        (Check, true, 1, 0),
    ] {
        let (machine, port) = machine(State { installed: installed_before, ..Default::default() }).await;
        let world = Outside { cancel_at: Some(at), ..Default::default() };
        let done = async {
            let mut server = entered(&world, login(port, PASSWORD), None).await?;
            server.plan(&world, &world.cancel).await?;
            server.install(&world, &world.cancel).await.map(drop)
        };
        assert_eq!(done.await, Err(Fail::Cancelled), "{at:?}");
        assert_eq!((ran(&machine, "setup.sh install"), ran(&machine, "setup.sh remove")), (scripts, removes), "{at:?} {installed_before}");
        assert_eq!(lock(&machine).installed, installed_before, "{at:?}");
    }
}

#[tokio::test]
async fn cancel_while_the_archive_is_sent_runs_no_second_install() {
    let (machine, port) = machine(State { install_error: Some("download"), ..Default::default() }).await;
    let world = Outside { cancel_at: Some(ServerStep::Download), ..Default::default() };
    let (_server, done) = set_up(&world, port).await;
    assert_eq!(done.err(), Some(Fail::Cancelled));
    assert_eq!((ran(&machine, "setup.sh install"), ran(&machine, "sb.tgz")), (1, 0));
}

#[tokio::test]
async fn removal() {
    for (installed, error, drop_at, want) in [
        (true, None, Drop_::Never, Ok(true)),
        (false, None, Drop_::Never, Ok(false)),
        (true, Some("not_ours"), Drop_::Never, Err(Fail::DirTaken)),
        (true, Some("remove"), Drop_::Never, Err(Fail::RemoveFailed)),
        (true, Some("busy"), Drop_::Never, Err(Fail::Busy)),
        (true, None, Drop_::Remove, Err(Fail::Interrupted)),
    ] {
        let state = State { installed, remove_error: error, drop_at, ..Default::default() };
        let (_machine, port) = machine(state).await;
        let world = Outside::default();
        let mut server = entered(&world, login(port, PASSWORD), None).await.unwrap();
        assert_eq!(server.remove(&world).await, want);
    }
}

#[test]
fn login_input_is_checked_before_it_reaches_commands() {
    let try_login = |host: &str, port, user: &str, password: &str| {
        let auth = ServerAuth::Password(password.into());
        Login::new(ServerLogin { host: host.into(), port, user: user.into(), auth }).map(|l| l.host)
    };
    assert_eq!(try_login(" 203.0.113.5 ", 22, "root", "p w"), Ok("203.0.113.5".into()));
    assert_eq!(try_login("[2001:db8::1]", 22, "root", "p"), Ok("2001:db8::1".into()));
    assert_eq!(try_login("vps-1.example.com", 22, "admin_1", "p"), Ok("vps-1.example.com".into()));
    for (host, port, user, password) in [
        ("", 22, "root", "p"),
        ("a b", 22, "root", "p"),
        ("x;reboot", 22, "root", "p"),
        ("1.2.3.4:22", 22, "root", "p"),
        ("h", 0, "root", "p"),
        ("h", 22, "-o", "p"),
        ("h", 22, "a'b", "p"),
        ("h", 22, "root", ""),
        ("h", 22, "root", "a\nreboot"),
    ] {
        assert!(matches!(try_login(host, port, user, password), Err(Fail::Input(_))), "{host} {port} {user} {password:?}");
    }
}

#[test]
fn the_pinned_release_is_what_goes_to_the_server() {
    let world = Network::new(None, None, Box::new(|_| {}));
    for arch in ["amd64", "arm64"] {
        let (url, sum) = world.archive(arch);
        assert!(url.starts_with("https://github.com/SagerNet/sing-box/releases/download/v1.14.10/") && url.ends_with(&format!("linux-{arch}-musl.tar.gz")), "{url}");
        assert!(sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()), "{sum}");
    }
    // переводы строк Windows сломали бы сценарий на сервере
    assert!(!SCRIPT.contains('\r'));
}
