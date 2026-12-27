//! Приём соединений: CONNECT и обычный HTTP уходят в туннель, остальное — адреса самого релея.

use super::gate::{gated, identity, Report, HOLD};
use super::local::respond;
use super::streams::{copy_both, End};
use super::upstream::{send, Stream, TunnelError};
use super::Relay;
use crate::config::ProxyEntry;
use crate::route::{host_of, Route};
use std::io::ErrorKind;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const ESTABLISHED: &[u8] = b"HTTP/1.1 200 Connection established\r\nProxy-Agent: airoute\r\n\r\n";
const HEAD_LIMIT: usize = 64 * 1024;
/// Обычный туннель открывается быстрее даже у далёкого прокси.
const SLOW_DIAL: Duration = Duration::from_secs(1);
const BLOCKED: &str = "AIRoute отклонил адрес: телеметрия или реклама";
const SHUT: &str = "AIRoute: прокси сейчас не работает или не подходит по стране, соединение с сервисом ИИ не открыто";

/// Пауза после сбоя accept. Обрыв одного клиента ждать не заставляет; остальные ошибки (кончились
/// сокеты или память) повторяются сразу же, и без паузы цикл занял бы целое ядро.
fn accept_pause(e: &std::io::Error) -> Option<Duration> {
    let one_client = matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused);
    (!one_client).then_some(Duration::from_millis(200))
}

impl Relay {
    pub async fn serve(self, ln: TcpListener) {
        self.logf(format!("служба: релей 127.0.0.1:{} запущен", self.port));
        let relay = Arc::new(self);
        loop {
            match ln.accept().await {
                Ok((sock, _)) => {
                    let relay = relay.clone();
                    tokio::spawn(async move {
                        let _ = sock.set_nodelay(true);
                        if let Err(e) = relay.handle(sock).await {
                            relay.logf(e);
                        }
                    });
                }
                Err(e) => {
                    if let Some(pause) = accept_pause(&e) {
                        tokio::time::sleep(pause).await;
                    }
                }
            }
        }
    }

    async fn handle(&self, sock: TcpStream) -> Result<(), String> {
        let mut client = BufReader::new(sock);
        let Some(head) = read_head(&mut client).await? else { return Ok(()) };
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        req.parse(&head).map_err(|e| format!("плохой запрос: {e}"))?;
        let target = req.path.unwrap_or("");

        if req.method == Some("CONNECT") {
            let own = self.own_probe(&req);
            self.connect(client, target, own).await
        } else if target.starts_with("http://") {
            self.forward_http(client, &req, target).await
        } else {
            self.local(client.into_inner(), &req).await
        }
    }

    /// CONNECT: туннель до сайта, дальше байты идут как есть.
    async fn connect(&self, mut client: BufReader<TcpStream>, target: &str, own: bool) -> Result<(), String> {
        if self.blocks(target) {
            return self.deny(client.get_mut(), target).await;
        }
        let guard = (!own && self.gated(target)).then(|| self.gate.mark());
        if guard.is_some() && !self.admit().await {
            return self.hold_back(client.get_mut(), target).await;
        }
        let started = Instant::now();
        match self.dial_proven(target, guard.is_some()).await {
            Ok(None) => self.hold_back(client.get_mut(), target).await,
            Ok(Some((up, via, route))) => {
                if !self.still_open(guard).await {
                    return self.hold_back(client.get_mut(), target).await;
                }
                client.get_mut().write_all(ESTABLISHED).await.map_err(|e| e.to_string())?;
                self.pipe(client, up, Vec::new(), (target, &via.name), started, guard.map(|mark| (mark, route))).await
            }
            Err(e) => {
                self.logf(format!("CONNECT {target}: {e}"));
                self.refuse(client.get_mut(), target, e, started, own).await
            }
        }
    }

    /// Обычный HTTP: туннель до сайта и запрос в обычной форме.
    async fn forward_http(&self, mut client: BufReader<TcpStream>, req: &httparse::Request<'_, '_>, target: &str) -> Result<(), String> {
        let started = Instant::now();
        let (host_port, request) = forward_request(req, target)?;
        if self.blocks(&host_port) {
            return self.deny(client.get_mut(), &host_port).await;
        }
        let own = self.own_probe(req);
        let guard = (!own && self.gated(&host_port)).then(|| self.gate.mark());
        if guard.is_some() && !self.admit().await {
            return self.hold_back(client.get_mut(), &host_port).await;
        }
        match self.dial_proven(&host_port, guard.is_some()).await {
            Ok(None) => self.hold_back(client.get_mut(), &host_port).await,
            Ok(Some((up, via, route))) => {
                if !self.still_open(guard).await {
                    return self.hold_back(client.get_mut(), &host_port).await;
                }
                self.pipe(client, up, request, (&host_port, &via.name), started, guard.map(|mark| (mark, route))).await
            }
            Err(e) => self.refuse(client.get_mut(), &host_port, e, started, own).await,
        }
    }

    /// Туннель; для сервиса ИИ — вместе с ответом о стране выхода. Спрашивается одновременно, но пока ответа нет, от
    /// клиента в туннель не уходит ни байта. None — страна не подтверждена. Если за это время выбрали другой прокси,
    /// туннель открывается заново, уже через него. Вместе с туннелем — номер, под которым прокси знает заслонка.
    async fn dial_proven(&self, target: &str, ai: bool) -> Result<Option<(Box<dyn Stream>, ProxyEntry, u64)>, TunnelError> {
        if !ai {
            let route = self.gate.route();
            return self.dial(target).await.map(|(up, via)| Some((up, via, route)));
        }
        loop {
            let route = self.gate.route();
            // страна подтверждается ровно у того прокси, через который открывается туннель: выбор мог только что смениться
            let via = self.active()?;
            let of = identity(&via);
            let started = Instant::now();
            let dialing = async {
                let dialed = self.dial_by(&via, target).await.map_err(Some)?;
                self.opened(&dialed.1, route, started);
                Ok(dialed)
            };
            let proof = async { self.gate.proven(of).await.then(Instant::now).ok_or(None) };
            let got = tokio::try_join!(dialing, proof);
            let moved = || self.active().is_ok_and(|now| identity(&now) != of);
            if moved() {
                continue;
            }
            // туннель открывался долго: ответ о стране успел устареть
            let aged = got.as_ref().is_ok_and(|(_, proven)| proven.elapsed() > SLOW_DIAL);
            if aged && !self.gate.proven(of).await {
                if moved() {
                    continue;
                }
                return Ok(None);
            }
            return match got {
                Ok(((up, via), _)) => Ok(Some((up, via, route))),
                Err(None) => Ok(None),
                Err(Some(e)) => Err(e),
            };
        }
    }

    /// Пока открывался туннель, заслонка могла закрыться, даже если уже открылась снова. Без отметки (не сервис ИИ) — true.
    async fn still_open(&self, guard: Option<u64>) -> bool {
        match guard {
            Some(mark) => self.admit().await && self.gate.mark() == mark,
            None => true,
        }
    }

    /// Настоящее соединение открылось — прокси ответил. У прокси через sing-box его открывает местный sing-box, ещё не связавшись
    /// с сервером, и это ни о чём не говорит: там считаются только пришедшие данные.
    fn opened(&self, via: &ProxyEntry, route: u64, started: Instant) {
        if !via.proxy.via_singbox() {
            self.gate.received(route);
            self.gate.report(Report::Opened(started.elapsed().as_millis() as u64));
        }
    }

    fn blocks(&self, target: &str) -> bool {
        matches!(self.loaded().rules.of(host_of(target)), Some(Route::Block | Route::BlockInRelay))
    }

    fn gated(&self, target: &str) -> bool {
        gated(&self.loaded().rules, host_of(target))
    }

    /// Проверки самой программы (у них токен из настроек) заслонку не спрашивают: ими и выясняется, открывать ли её.
    fn own_probe(&self, req: &httparse::Request<'_, '_>) -> bool {
        let Some(given) = req.headers.iter().find(|h| h.name.eq_ignore_ascii_case("proxy-authorization")) else { return false };
        let token = &self.config().token;
        !token.is_empty() && given.value == own_credentials(token).as_bytes()
    }

    async fn admit(&self) -> bool {
        self.gate.touch();
        self.gate.pass(HOLD).await
    }

    async fn hold_back(&self, client: &mut TcpStream, target: &str) -> Result<(), String> {
        self.stats.refused(target, SHUT);
        reject(client, 503, SHUT).await;
        Ok(())
    }

    /// Телеметрию и рекламу релей не открывает: соединения с прокси нет.
    /// В service.log ничего не пишется — программы повторяют такие запросы без конца; в окне они видны в журнале.
    async fn deny(&self, client: &mut TcpStream, target: &str) -> Result<(), String> {
        self.stats.refused(target, BLOCKED);
        reject(client, 403, BLOCKED).await;
        Ok(())
    }

    /// Туннель не открылся: строка в статистику и ответ клиенту.
    async fn refuse(&self, client: &mut TcpStream, target: &str, e: TunnelError, started: Instant, own: bool) -> Result<(), String> {
        let text = e.to_string();
        // 407 — только своим проверкам: браузер принял бы его за вопрос самого релея и спросил бы логин для 127.0.0.1
        let code = if own { e.status() } else { 502 };
        self.stats.record(target, "", 0, 0, started.elapsed(), Some(text.clone()));
        reject(client, code, &text).await;
        Ok(())
    }

    /// Досылает прокси `first` и то, что клиент прислал вместе с заголовком, гоняет байты в обе стороны
    /// и записывает итог в статистику.
    async fn pipe(
        &self,
        mut client: BufReader<TcpStream>,
        mut up: Box<dyn Stream>,
        mut first: Vec<u8>,
        // куда и через какой прокси
        (target, via): (&str, &str),
        started: Instant,
        // для соединения с сервисом ИИ: отметка заслонки и номер прокси
        guard: Option<(u64, u64)>,
    ) -> Result<(), String> {
        // обычный HTTP: клиенту ещё не отвечено (CONNECT своё «200» уже получил)
        let plain = !first.is_empty();
        first.extend_from_slice(client.buffer());
        if !first.is_empty() {
            if let Err(e) = send(&mut up, &first).await {
                self.stats.record(target, via, 0, 0, started.elapsed(), Some(e.to_string()));
                if plain {
                    reject(client.get_mut(), 502, &e.to_string()).await;
                }
                return Err(format!("{target}: {e}"));
            }
        }
        let open = self.stats.open(target);
        open.add(first.len() as u64, 0);
        // ошибка здесь — обычный обрыв со стороны клиента или прокси: не пишется, но трафик считается
        let closed = async {
            match guard {
                Some((mark, _)) => self.gate.closed(mark).await,
                None => std::future::pending().await,
            }
        };
        let held = guard.is_some().then(|| self.gate.hold_open());
        let heard = || {
            if let Some((_, route)) = guard {
                self.gate.received(route);
            }
        };
        let (sent, received, end) = copy_both(&mut client.into_inner(), up, closed, heard, |up, down| open.add(up, down)).await;
        drop(held);
        // открытое соединение оборвалось со стороны прокси — повод проверить связь сразу
        match end {
            End::Broken => self.gate.report(Report::Failure),
            End::ByProxy if guard.is_some() => self.gate.ended_by_proxy(),
            _ => {}
        }
        open.close(target, via, first.len() as u64 + sent, received, started.elapsed());
        Ok(())
    }
}

/// Заголовок, по которому релей узнаёт проверки самой программы.
fn own_credentials(token: &str) -> String {
    use base64::Engine;
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("airoute:{token}")))
}

/// Отказ без попытки соединиться. Клиент мог уже уйти: это не повод для строки в журнале.
async fn reject(client: &mut TcpStream, code: u16, text: &str) {
    let _ = respond(client, code, text).await;
    // Тело запроса дочитывается и выбрасывается: если закрыть соединение с непрочитанными данными,
    // Windows обрывает его, и клиент вместо ответа видит сброс.
    let _ = client.shutdown().await;
    let mut rest = client.take(1024 * 1024);
    let _ = tokio::time::timeout(Duration::from_secs(1), tokio::io::copy(&mut rest, &mut tokio::io::sink())).await;
}

/// Запрос в абсолютной форме → адрес «сайт:порт» и тот же запрос в обычной форме, без заголовков для прокси.
fn forward_request(req: &httparse::Request<'_, '_>, target: &str) -> Result<(String, Vec<u8>), String> {
    let url = url::Url::parse(target).map_err(|e| e.to_string())?;
    let host_port = format!("{}:{}", url.host_str().unwrap_or(""), url.port_or_known_default().unwrap_or(80));
    let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
    let mut out = format!("{} {}{query} HTTP/1.1\r\n", req.method.unwrap_or(""), url.path()).into_bytes();
    let hop = ["proxy-authorization", "proxy-connection", "connection", "keep-alive"];
    for h in req.headers.iter().filter(|h| !hop.iter().any(|name| h.name.eq_ignore_ascii_case(name))) {
        // значение копируется байтами: в нём может быть не UTF-8
        for part in [h.name.as_bytes(), b": ", h.value, b"\r\n"] {
            out.extend_from_slice(part);
        }
    }
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    Ok((host_port, out))
}

/// Заголовок запроса до пустой строки. Всё, что пришло следом, остаётся в буфере `r`.
/// None — клиент не прислал ни байта: браузеры открывают соединения впрок, и это не событие для журнала.
async fn read_head<R: AsyncRead + Unpin>(r: &mut BufReader<R>) -> Result<Option<Vec<u8>>, String> {
    let mut head = Vec::with_capacity(1024);
    loop {
        // ограничено само чтение, а не только проверка после него: строка без конца не должна копиться в памяти;
        // +2 — на закрывающую пустую строку после заголовка ровно в предел
        let room = (HEAD_LIMIT + 2 - head.len()) as u64;
        let mut limited = (&mut *r).take(room);
        let read = tokio::time::timeout(Duration::from_secs(30), limited.read_until(b'\n', &mut head)).await;
        if head.is_empty() {
            return Ok(None);
        }
        let n = read.map_err(|_| "клиент молчит".to_string())?.map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("соединение закрыто".into());
        }
        if head.ends_with(b"\r\n\r\n") || head.ends_with(b"\n\n") {
            return Ok(Some(head));
        }
        if head.len() > HEAD_LIMIT {
            return Err("слишком длинный заголовок".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_pauses_only_on_errors_that_would_repeat_at_once() {
        for kind in [ErrorKind::ConnectionAborted, ErrorKind::ConnectionReset, ErrorKind::ConnectionRefused] {
            assert_eq!(accept_pause(&kind.into()), None);
        }
        for e in [ErrorKind::OutOfMemory.into(), std::io::Error::from_raw_os_error(10055), std::io::Error::other("x")] {
            assert_eq!(accept_pause(&e), Some(Duration::from_millis(200)), "{e}");
        }
    }

    async fn head_of(input: &[u8]) -> Result<Option<usize>, String> {
        read_head(&mut BufReader::new(input)).await.map(|h| h.map(|h| h.len()))
    }

    #[tokio::test]
    async fn head_limit_is_checked_the_same_way_as_before() {
        // строки по 1 КиБ, затем «хвост»: заголовок до закрывающей строки ровно в предел ещё годится
        let fill = |len: usize| {
            let mut v = format!("{}\r\n", "a".repeat(1022)).repeat(63).into_bytes();
            v.extend(format!("{}\r\n", "b".repeat(len - v.len() - 2)).into_bytes());
            v.extend_from_slice(b"\r\n");
            v
        };
        assert_eq!(head_of(&fill(HEAD_LIMIT)).await, Ok(Some(HEAD_LIMIT + 2)));
        assert_eq!(head_of(&fill(HEAD_LIMIT + 1)).await, Err("слишком длинный заголовок".into()));
        assert_eq!(head_of(&vec![b'a'; 3 * HEAD_LIMIT]).await, Err("слишком длинный заголовок".into()));
        assert_eq!(head_of(b"GET / HTTP/1.1\r\n").await, Err("соединение закрыто".into()));
        assert_eq!(head_of(b"a\n\nrest").await, Ok(Some(3)));
        assert_eq!(head_of(b"").await, Ok(None));
    }
}
