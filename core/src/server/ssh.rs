//! SSH: соединение с проверкой отпечатка, вход, команды и передача файла. Что именно выполнять, решает mod.rs.
//!
//! Ничего из переданного и полученного здесь не пишется в журнал и не попадает в тексты ошибок.

use super::{Auth, Fail};
use crate::lock;
use crate::relay::Stream;
use russh::client::{self, Handle, KeyboardInteractiveAuthResponse as Interactive};
use russh::keys::{decode_secret_key, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{Channel, ChannelMsg, Disconnect, MethodKind};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

/// Соединение, обмен ключами и каждый шаг входа.
const HANDSHAKE: Duration = Duration::from_secs(20);
const LOGIN: Duration = Duration::from_secs(30);
/// Кусок файла, который не уходит дольше этого, не уйдёт уже никогда.
const STALL: Duration = Duration::from_secs(60);
const CHUNK: usize = 32 * 1024;
/// Сколько вывода команды помнить: наши ответы короткие, остальное не нужно.
const OUTPUT_LIMIT: usize = 64 * 1024;
const KEY_LIMIT: u64 = 64 * 1024;

struct HostKey {
    trusted: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for HostKey {
    type Error = russh::Error;

    /// Вызывается до входа: при чужом ключе пароль не отправляется вовсе.
    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, russh::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else { return Ok(false) };
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let trusted = self.trusted.as_ref().is_none_or(|t| *t == fingerprint);
        *lock(&self.seen) = Some(fingerprint);
        Ok(trusted)
    }
}

pub(super) struct Output {
    /// Код завершения; команды, у которой связь оборвалась раньше, здесь не бывает.
    pub code: u32,
    pub stdout: String,
    pub stderr: String,
}

pub(super) struct Ssh {
    handle: Handle<HostKey>,
    pub fingerprint: String,
}

/// Рукопожатие поверх готового соединения. `trusted` — отпечаток, кроме которого ничему не верить.
pub(super) async fn handshake(stream: Box<dyn Stream>, trusted: Option<&str>) -> Result<Ssh, Fail> {
    let seen = Arc::new(Mutex::new(None));
    let handler = HostKey { trusted: trusted.map(str::to_string), seen: seen.clone() };
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    let connected = tokio::time::timeout(HANDSHAKE, client::connect_stream(Arc::new(config), stream, handler)).await;
    let fingerprint = lock(&seen).clone();
    if let (Some(now), Some(before)) = (&fingerprint, trusted) {
        if now != before {
            return Err(Fail::HostKeyChanged(now.clone()));
        }
    }
    match connected {
        Ok(Ok(handle)) => Ok(Ssh { handle, fingerprint: fingerprint.ok_or(Fail::Unreachable)? }),
        Ok(Err(russh::Error::NoCommonAlgo { .. })) => Err(Fail::OldSsh),
        _ => Err(Fail::Unreachable),
    }
}

/// Прямое соединение с сервером.
pub(super) async fn dial(host: &str, port: u16) -> Result<Box<dyn Stream>, Fail> {
    let stream = tokio::time::timeout(HANDSHAKE, tokio::net::TcpStream::connect((host, port))).await;
    let stream = stream.map_err(|_| Fail::Unreachable)?.map_err(|_| Fail::Unreachable)?;
    let _ = stream.set_nodelay(true);
    Ok(Box::new(stream))
}

/// Файл ключа пользователя. Читается целиком в память и стирается из неё вместе с паролем.
fn load_key(path: &str, passphrase: &str) -> Result<PrivateKey, Fail> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= KEY_LIMIT) {
        return Err(Fail::KeyBad);
    }
    let text = Zeroizing::new(std::fs::read_to_string(path).map_err(|_| Fail::KeyBad)?);
    // у ключа PuTTY без пароля ошибка разбора не говорит, что он зашифрован: это видно по заголовку
    if passphrase.is_empty() && text.starts_with("PuTTY-User-Key-File-") && !text.contains("Encryption: none") {
        return Err(Fail::KeyLocked);
    }
    decode_secret_key(&text, (!passphrase.is_empty()).then_some(passphrase)).map_err(|e| match e {
        russh::keys::Error::KeyIsEncrypted => Fail::KeyLocked,
        _ if !passphrase.is_empty() => Fail::Passphrase,
        _ => Fail::KeyBad,
    })
}

async fn limited<T>(step: impl std::future::Future<Output = Result<T, russh::Error>>) -> Result<T, Fail> {
    tokio::time::timeout(LOGIN, step).await.map_err(|_| Fail::Interrupted)?.map_err(|_| Fail::Interrupted)
}

impl Ssh {
    pub(super) async fn login(&mut self, user: &str, auth: &Auth) -> Result<(), Fail> {
        match auth {
            Auth::Password(password) => self.password(user, password).await,
            Auth::Key { path, passphrase } => {
                let key = load_key(path, passphrase)?;
                let hash = limited(self.handle.best_supported_rsa_hash()).await?.flatten();
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), hash);
                let accepted = limited(self.handle.authenticate_publickey(user, key)).await?.success();
                if accepted { Ok(()) } else { Err(Fail::KeyRejected) }
            }
        }
    }

    /// Паролем, а где сервер его так не принимает (Alpine, PAM) — ответом на его вопрос о пароле.
    async fn password(&mut self, user: &str, password: &str) -> Result<(), Fail> {
        let methods = match limited(self.handle.authenticate_none(user)).await? {
            client::AuthResult::Success => return Ok(()),
            client::AuthResult::Failure { remaining_methods, .. } => remaining_methods,
        };
        if methods.contains(&MethodKind::Password) {
            // одна попытка: вторая другим способом считалась бы у сервера ещё одной неудачей
            let accepted = limited(self.handle.authenticate_password(user, password)).await?.success();
            return if accepted { Ok(()) } else { Err(Fail::AuthFailed) };
        }
        if !methods.contains(&MethodKind::KeyboardInteractive) {
            return Err(Fail::KeyOnly);
        }
        let mut reply = limited(self.handle.authenticate_keyboard_interactive_start(user, None::<String>)).await?;
        let mut answered = false;
        for _ in 0..4 {
            let prompts = match reply {
                Interactive::Success => return Ok(()),
                Interactive::Failure { .. } => return Err(Fail::AuthFailed),
                Interactive::InfoRequest { prompts, .. } => prompts,
            };
            // пароль отдаётся только на скрытый вопрос о пароле и только один раз
            let answers = match prompts.as_slice() {
                [] => vec![],
                [p] if !answered && !p.echo && p.prompt.to_lowercase().contains("assword") => {
                    answered = true;
                    vec![password.to_string()]
                }
                _ => return Err(Fail::Prompt),
            };
            reply = limited(self.handle.authenticate_keyboard_interactive_respond(answers)).await?;
        }
        Err(Fail::Prompt)
    }

    async fn channel(&self) -> Result<Channel<client::Msg>, Fail> {
        limited(self.handle.channel_open_session()).await
    }

    /// Выполняет команду; `input` уходит ей на вход, `on_line` получает строки по мере появления.
    /// `silence` — сколько можно ничего не слышать.
    pub(super) async fn exec(&self, command: &str, input: &[u8], silence: Duration, on_line: &mut (dyn FnMut(&str) + Send)) -> Result<Output, Fail> {
        let mut channel = self.channel().await?;
        limited(channel.exec(true, command)).await?;
        // команда могла уже закончиться, не читая вход: это не ошибка, её ответ впереди
        if !input.is_empty() {
            let _ = tokio::time::timeout(STALL, channel.data(input)).await.map_err(|_| Fail::Interrupted)?;
        }
        let _ = channel.eof().await;
        collect(&mut channel, silence, on_line).await
    }

    /// Передаёт файл командой `cat`: SFTP есть не на всех серверах. Целость проверяется по размеру.
    pub(super) async fn upload(&self, path: &str, data: &[u8], on_sent: &mut (dyn FnMut(usize) + Send)) -> Result<(), Fail> {
        let mut channel = self.channel().await?;
        limited(channel.exec(true, format!("sh -c 'cat > {path} && wc -c < {path}'"))).await?;
        let mut sent = 0;
        for chunk in data.chunks(CHUNK) {
            let sending = tokio::time::timeout(STALL, channel.data(chunk)).await;
            sending.map_err(|_| Fail::Interrupted)?.map_err(|_| Fail::Interrupted)?;
            sent += chunk.len();
            on_sent(sent);
        }
        limited(channel.eof()).await?;
        let output = collect(&mut channel, STALL, &mut |_| {}).await?;
        match output.stdout.trim().parse::<usize>() {
            Ok(size) if output.code == 0 && size == data.len() => Ok(()),
            _ => Err(Fail::Checksum),
        }
    }

    /// Меняет просроченный пароль: сервер сам спрашивает старый и новый, как только открыт терминал.
    /// Удалось ли, проверяется входом с новым паролем, а не по словам сервера.
    pub(super) async fn change_password(&self, old: &str, new: &str) -> Result<(), Fail> {
        let mut channel = self.channel().await?;
        limited(channel.request_pty(false, "dumb", 200, 50, 0, 0, &[])).await?;
        limited(channel.exec(true, "true")).await?;
        let (mut tail, mut asked_old, mut asked_new) = (String::new(), 0, 0);
        loop {
            let message = tokio::time::timeout(LOGIN, channel.wait()).await.map_err(|_| Fail::Interrupted)?;
            let data = match message {
                None => return Ok(()),
                Some(ChannelMsg::Data { data }) => data,
                Some(_) => continue,
            };
            tail.push_str(&String::from_utf8_lossy(&data).to_lowercase());
            let question = tail.trim_end();
            if !(question.ends_with(':') && question.rsplit(['\n', '\r']).next().is_some_and(|l| l.contains("password"))) {
                continue;
            }
            let line = question.rsplit(['\n', '\r']).next().unwrap_or("");
            // «New password», «Retype new password», у Alpine «Retype password»
            let answer = if line.contains("new") || line.contains("retype") {
                asked_new += 1;
                new
            } else {
                asked_old += 1;
                old
            };
            // третий вопрос о новом — значит, сервер его не принял; второй о старом — не принял старый
            if asked_new > 2 || asked_old > 1 {
                return Err(Fail::WeakPassword);
            }
            let typed = Zeroizing::new(format!("{answer}\n"));
            limited(channel.data(typed.as_bytes())).await?;
            tail.clear();
        }
    }

    pub(super) async fn close(self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.handle.disconnect(Disconnect::ByApplication, "", "en")).await;
    }
}

async fn collect(channel: &mut Channel<client::Msg>, silence: Duration, on_line: &mut (dyn FnMut(&str) + Send)) -> Result<Output, Fail> {
    let (mut stdout, mut stderr, mut code, mut read) = (Vec::new(), Vec::new(), None, 0);
    loop {
        match tokio::time::timeout(silence, channel.wait()).await.map_err(|_| Fail::Interrupted)? {
            None => break,
            Some(ChannelMsg::Data { data }) => {
                if stdout.len() < OUTPUT_LIMIT {
                    stdout.extend_from_slice(&data);
                }
                while let Some(end) = stdout[read..].iter().position(|&b| b == b'\n') {
                    on_line(&String::from_utf8_lossy(&stdout[read..read + end]));
                    read += end + 1;
                }
            }
            Some(ChannelMsg::ExtendedData { data, .. }) if stderr.len() < OUTPUT_LIMIT => stderr.extend_from_slice(&data),
            Some(ChannelMsg::ExitStatus { exit_status }) => code = Some(exit_status),
            _ => {}
        }
    }
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
    Ok(Output { code: code.ok_or(Fail::Interrupted)?, stdout: text(stdout), stderr: text(stderr) })
}
