//! Вопросы к прокси и службам. Всё идёт прямо через выбранный прокси, мимо релея и его заслонки.

use super::country::{code, Answer};
use super::{Dear, Seen};
use crate::config::ProxyEntry;
use crate::lock;
use crate::proxy::Proxy;
use crate::relay::{probe_tunnel, tls, Stream, TunnelError};
use crate::singbox::Ports;
use std::future::Future;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinSet;

const AGENT: &str = "Mozilla/5.0 (AIRoute)";
/// Сколько читать: заголовки с запасом, а тела не больше 4 КБ — у служб оно в сотни байт, а ошибочный адрес может
/// отдать страницу на сотни килобайт.
const HEAD_LIMIT: usize = 16 * 1024;
const BODY_LIMIT: usize = 4 * 1024;

/// Как служба называет страну.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceKind {
    /// Строки «loc=DE» и «ip=…» (Cloudflare).
    Trace,
    /// Только код страны.
    Text,
    /// Поле «country» в JSON.
    Json,
}

#[derive(Clone, Debug)]
pub struct Source {
    pub host: String,
    pub port: u16,
    pub path: String,
    pub tls: bool,
    pub kind: SourceKind,
}

impl Source {
    fn https(host: &str, path: &str, kind: SourceKind) -> Source {
        Source { host: host.into(), port: 443, path: path.into(), tls: true, kind }
    }
}

/// Куда обращаться. Отдельно, чтобы тесты подставляли свои адреса и фальшивый прокси.
#[derive(Clone, Debug)]
pub struct Targets {
    /// Две независимые цели проверки живости: открывается только туннель, ничего не передаётся.
    pub live: [(String, u16); 2],
    /// Через sing-box туннель «открывается» ещё до связи с сервером, поэтому нужен настоящий ответ: адрес и путь без TLS.
    pub plain: [(String, u16, String); 2],
    /// Службы на тех же адресах, что и сервисы ИИ: им виден тот же выход.
    pub ai: Vec<Source>,
    /// Запасные и независимые службы: спрашиваются по одной и только когда сервисы ИИ не назвали страну.
    pub others: Vec<Source>,
    /// Та же страница на адресе сервиса ИИ, но без TLS: втрое дешевле, поэтому спрашивается часто. Ответ никем не
    /// заверен, так что он может только встревожить; «можно» говорят лишь службы выше.
    pub glance: Source,
}

impl Default for Targets {
    fn default() -> Self {
        use SourceKind::*;
        let empty = "/generate_204";
        Targets {
            live: [("api.anthropic.com".into(), 443), ("www.gstatic.com".into(), 443)],
            plain: [("www.gstatic.com".into(), 80, empty.into()), ("cp.cloudflare.com".into(), 80, empty.into())],
            ai: vec![Source::https("api.anthropic.com", "/cdn-cgi/trace", Trace), Source::https("chatgpt.com", "/cdn-cgi/trace", Trace)],
            others: vec![
                Source::https("www.cloudflare.com", "/cdn-cgi/trace", Trace),
                Source::https("ipinfo.io", "/country", Text),
                Source::https("ipwho.is", "/", Json),
            ],
            glance: Source { host: "api.anthropic.com".into(), port: 80, path: "/cdn-cgi/trace".into(), tls: false, kind: Trace },
        }
    }
}

/// Почему проба не удалась.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub why: String,
    /// Прокси ответил сам (407, 502), а не пропал.
    pub answered: bool,
}

impl From<TunnelError> for Refusal {
    fn from(e: TunnelError) -> Self {
        Refusal { answered: e.answered(), why: e.to_string() }
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Refusal { why: why.into(), answered: false }
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Refusal { why, answered: false }
    }
}

/// Через что спрашивать.
#[derive(Clone)]
pub struct Way {
    pub entry: ProxyEntry,
    pub ports: Ports,
}

impl Way {
    async fn tunnel(&self, host: &str, port: u16, timeout: Duration) -> Result<Box<dyn Stream>, Refusal> {
        if self.entry.proxy.via_singbox() {
            self.ports.wait_start(&self.entry.id, Duration::from_secs(10)).await;
        }
        probe_tunnel(&self.entry.proxy, &self.ports, &self.entry.id, &format!("{host}:{port}"), timeout).await.map_err(Refusal::from)
    }
}

/// Что проверка живости помнит об активном прокси: открытое соединение, по которому бьётся «сердце», и пускает ли
/// прокси на порт 80, без которого это соединение не открыть.
#[derive(Default)]
pub struct Kept(std::sync::Mutex<Memory>);

/// Открытое соединение и когда по нему ответили в последний раз.
type Open = (Box<dyn Stream>, Instant);

#[derive(Default)]
struct Memory {
    /// Растёт, когда прежнее соединение больше не годится: проба, начатая раньше, своё не оставит.
    generation: u64,
    stream: Option<Open>,
    /// О каком прокси то, что ниже.
    proxy: Option<Proxy>,
    /// Отвечал ли он по порту 80 и сколько раз подряд не ответил там, где туннель открылся.
    answered: bool,
    refusals: u8,
    /// Сколько раз подряд молчавшее соединение оказалось закрытым.
    slept: u8,
}

/// Одна потеря пакета ещё не отказ прокси от порта 80.
const REFUSALS: u8 = 2;
/// Прокси закрывает простаивающие соединения: каждый редкий удар открывает новое.
const SLEPT: u8 = 3;

impl Memory {
    fn about(&mut self, proxy: &Proxy) {
        if self.proxy.as_ref() != Some(proxy) {
            self.proxy = Some(proxy.clone());
            (self.answered, self.refusals, self.slept) = (false, 0, 0);
        }
    }

    /// Соединение простояло `idle`, а прокси его закрыл.
    fn slept(&mut self, idle: Duration) {
        if idle >= Duration::from_secs(1) {
            self.slept = self.slept.saturating_add(1);
        }
    }
}

/// Закрыл ли прокси простаивающее соединение (или прислал то, о чём не просили).
fn ended(stream: &mut Box<dyn Stream>) -> bool {
    let mut byte = [0];
    let mut read = tokio::io::ReadBuf::new(&mut byte);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    std::pin::Pin::new(stream).poll_read(&mut cx, &mut read).is_ready()
}

impl Kept {
    /// Другой прокси, другая сеть, сон, обрыв: открытое соединение закрывается.
    pub fn forget(&self) {
        let mut memory = lock(&self.0);
        memory.generation += 1;
        memory.stream = None;
    }

    /// Открытое соединение, если прокси его ещё не закрыл.
    fn take(&self, proxy: &Proxy) -> (u64, Option<Open>) {
        let mut memory = lock(&self.0);
        let Some((mut stream, used)) = memory.stream.take() else { return (memory.generation, None) };
        if !ended(&mut stream) {
            return (memory.generation, Some((stream, used)));
        }
        memory.about(proxy);
        memory.slept(used.elapsed());
        (memory.generation, None)
    }

    fn put(&self, generation: u64, stream: Box<dyn Stream>) {
        let mut memory = lock(&self.0);
        if memory.generation == generation {
            memory.stream = Some((stream, Instant::now()));
        }
    }

    /// Во сколько обходится проба этому прокси.
    pub fn dear(&self, proxy: &Proxy) -> Dear {
        let memory = lock(&self.0);
        if memory.proxy.as_ref() != Some(proxy) {
            Dear::Never
        } else if memory.refusals >= REFUSALS {
            Dear::Always
        } else if memory.slept >= SLEPT {
            Dear::Rare
        } else {
            Dear::Never
        }
    }

    /// Соединение простояло `idle` и ответило или оказалось закрытым.
    fn slept(&self, proxy: &Proxy, idle: Duration, answered: bool) {
        let mut memory = lock(&self.0);
        memory.about(proxy);
        if answered {
            memory.slept = 0;
        } else {
            memory.slept(idle);
        }
    }

    /// Туннель открылся, а удар сердца: ответил (`Some(true)`), получил отказ или всё ещё молчит (`None`). Молчание
    /// прокси, который по порту 80 уже отвечал, — задержка, а не отказ.
    fn note(&self, proxy: &Proxy, beat: Option<bool>) {
        let mut memory = lock(&self.0);
        memory.about(proxy);
        match beat {
            Some(true) => (memory.answered, memory.refusals) = (true, 0),
            None if memory.answered => {}
            _ => memory.refusals = memory.refusals.saturating_add(1),
        }
    }
}

/// Как ведёт себя задержка: сглаженное значение и разброс (RFC 6298). По ним видно, какое молчание ещё обычно.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rhythm {
    usual: f64,
    spread: f64,
    seen: bool,
}

/// Пока задержка не измерена, мс.
const UNKNOWN: u64 = 500;
/// Меньше этого запаса не бывает: столько добавляют таймеры Windows и просыпающийся Wi-Fi, мс.
const SLACK: f64 = 80.0;
const LATE_MAX: f64 = 1_500.0;

impl Rhythm {
    pub fn note(&mut self, ms: u64) {
        let ms = ms as f64;
        if self.seen {
            self.spread += ((self.usual - ms).abs() - self.spread) / 4.0;
            self.usual += (ms - self.usual) / 8.0;
        } else {
            *self = Rhythm { usual: ms, spread: ms / 2.0, seen: true };
        }
    }

    pub fn usual(&self) -> u64 {
        self.usual as u64
    }

    /// Через сколько молчание становится подозрительным.
    pub fn late(&self) -> Duration {
        if !self.seen {
            return Duration::from_millis(UNKNOWN);
        }
        Duration::from_millis((self.usual + (4.0 * self.spread).max(self.usual / 2.0).max(SLACK)).min(LATE_MAX) as u64)
    }
}

/// Сколько терпеть.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// После скольких молчания первой пробы сомневаться и начинать следующую: по открытому соединению (один круг) и по
    /// новому.
    pub late: Duration,
    pub late_open: Duration,
    /// Шаг следующих проб: они идут, не дожидаясь прежних, поэтому оживший прокси виден сразу.
    pub again: Duration,
    /// Срок на все пробы вместе.
    pub limit: Duration,
    /// Столько отказы не считаются ответом: сеть только поднимается или прокси ещё запускается.
    pub forgive: Duration,
}

/// Что ответило на проверку живости.
pub enum Reply {
    /// Прежнее открытое соединение, за столько миллисекунд.
    Beat(u64),
    /// Новый туннель. Он уже открыт до службы, которую всё равно спрашивать о стране.
    Opened(u64, Option<Ready>),
    /// Пробы молчали, но настоящие соединения что-то получали.
    Heard,
}

/// Туннель, открытый пробой, и куда он ведёт.
pub struct Ready {
    stream: Box<dyn Stream>,
    host: String,
    port: u16,
}

/// Отказавший прокси отвечает (407, 502): так часто, как закрытый порт, его не спрашивать.
const ANSWERED_AGAIN: Duration = Duration::from_secs(1);

/// Проверка живости: первая проба, а если она задумалась или отказала — `doubt` и следующие, по новым туннелям к разным
/// адресам. Живым прокси делает любой ответ; мёртвым — отказ двух разных адресов (отказ одного сайта — не отказ
/// прокси) или общее молчание до `limit`.
///
/// С `kept` (активный прокси) первая проба — маленький запрос по открытому соединению. Без него, а также когда прокси не
/// пускает на порт 80, — туннель; через sing-box туннель «открывается» ещё до связи с сервером, там запрос всегда.
/// `hunting` — прежние соединения ни при чём, прокси ищут: пробы идут туда, куда всё равно нужен туннель.
/// `heard` — получали ли настоящие соединения что-то после этого момента.
pub async fn alive(way: &Way, targets: &Targets, kept: Option<&Kept>, hunting: bool, patience: Patience, doubt: impl FnOnce(), heard: impl Fn(Instant) -> bool) -> Result<Reply, Refusal> {
    let proxy = &way.entry.proxy;
    let singbox = proxy.via_singbox();
    let kept = kept.filter(|k| singbox || !hunting && k.dear(proxy) != Dear::Always);
    let open = kept.filter(|_| !hunting).map(|k| k.take(proxy));
    let late = if open.as_ref().is_some_and(|(_, stream)| stream.is_some()) { patience.late } else { patience.late_open };
    let open = std::sync::Mutex::new(open);
    let (beat, open) = (&OnceLock::new(), &open);
    let deadline = Instant::now() + patience.limit;
    let probe = |i: usize| async move {
        let started = Instant::now();
        let left = deadline.saturating_duration_since(started);
        let ms = || started.elapsed().as_millis() as u64;
        match kept {
            Some(kept) if i == 0 => {
                let held = lock(open).take().map(|open| (kept, open));
                let answer = pulse(way, &targets.plain[0], held, left).await;
                // по истечении срока это молчание, а не отказ
                if answer.is_ok() || Instant::now() < deadline {
                    let _ = beat.set(answer.is_ok());
                }
                answer.map(|again| if again { Reply::Beat(ms()) } else { Reply::Opened(ms(), None) })
            }
            _ if singbox => pulse(way, &targets.plain[i % 2], None, left).await.map(|_| Reply::Opened(ms(), None)),
            _ => {
                // в поиске чаще туда, где потом спросят о стране: этим же туннелем
                let second = if hunting { i % 3 == 2 } else { (i + usize::from(kept.is_some())) % 2 == 1 };
                let (host, port) = &targets.live[usize::from(second)];
                let stream = way.tunnel(host, *port, left).await?;
                Ok(Reply::Opened(ms(), Some(Ready { stream, host: host.clone(), port: *port })))
            }
        }
    };
    let result = race(probe, Patience { late, ..patience }, doubt, heard).await;
    if let Some(kept) = kept.filter(|_| !singbox && result.is_ok()) {
        kept.note(proxy, beat.get().copied());
    }
    result
}

/// Пробы одна за другой, не дожидаясь прежних; первая удачная заканчивает всё.
async fn race<F: Future<Output = Result<Reply, Refusal>>>(probe: impl Fn(usize) -> F, patience: Patience, doubt: impl FnOnce(), heard: impl Fn(Instant) -> bool) -> Result<Reply, Refusal> {
    let started = tokio::time::Instant::now();
    let deadline = started + patience.limit;
    let (mut doubt, mut why, mut refused) = (Some(doubt), None, 0);
    let mut asking = vec![Box::pin(probe(0))];
    let (mut asked, mut next) = (1, started + patience.late);
    loop {
        let answer = tokio::select! {
            answer = first(&mut asking), if !asking.is_empty() => Some(answer),
            () = tokio::time::sleep_until(next.min(deadline)) => None,
        };
        let now = tokio::time::Instant::now();
        match answer {
            Some(Ok(reply)) => return Ok(reply),
            Some(Err(e)) => {
                refused += 1;
                let forgiven = now < started + patience.forgive;
                // вторая проба после первого отказа — сразу; дальше с шагом
                next = if refused == 1 && !forgiven { now } else { now + if e.answered { patience.again.max(ANSWERED_AGAIN) } else { patience.again } };
                why.get_or_insert(e);
                // молчит только прежнее соединение, а новым отказывают раз за разом — ждать его незачем
                let over = refused >= 2 && (asking.is_empty() || refused > 2) || asking.is_empty() && next >= deadline;
                if over && !forgiven {
                    break;
                }
            }
            None if now >= deadline => break,
            // программы прямо сейчас что-то получают: задумалась проба, а не прокси
            None if refused == 0 && heard(started.into_std()) => next = now + patience.late,
            None => {
                asking.push(Box::pin(probe(asked)));
                asked += 1;
                next = now + patience.again;
            }
        }
        if refused > 0 || asked > 1 {
            if let Some(doubt) = doubt.take() {
                doubt();
            }
        }
    }
    if refused == 0 && heard(started.into_std()) {
        return Ok(Reply::Heard);
    }
    Err(why.unwrap_or_else(|| "Прокси не ответил вовремя".into()))
}

/// Ждёт первую из проб; закончившаяся из списка убирается.
async fn first<F: Future>(asking: &mut Vec<std::pin::Pin<Box<F>>>) -> F::Output {
    std::future::poll_fn(|cx| {
        for i in 0..asking.len() {
            if let std::task::Poll::Ready(answer) = asking[i].as_mut().poll(cx) {
                drop(asking.swap_remove(i));
                return std::task::Poll::Ready(answer);
            }
        }
        std::task::Poll::Pending
    })
    .await
}

/// Маленький запрос по открытому соединению (`true`), а если его нет или оно оборвалось — по новому. Соединение остаётся
/// в `Kept`; без него — закрывается.
async fn pulse(way: &Way, (host, port, path): &(String, u16, String), kept: Option<(&Kept, (u64, Option<Open>))>, timeout: Duration) -> Result<bool, Refusal> {
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    let asked = async {
        let mut keep = None;
        if let Some((kept, (generation, open))) = kept {
            keep = Some((kept, generation));
            if let Some((mut stream, used)) = open {
                let answered = head_of(&mut stream, &request).await.is_ok();
                kept.slept(&way.entry.proxy, used.elapsed(), answered);
                if answered {
                    kept.put(generation, stream);
                    return Ok(true);
                }
            }
        }
        let mut stream = way.tunnel(host, *port, timeout).await?;
        let head = head_of(&mut stream, &request).await?;
        // ответ с телом оставил бы его в соединении
        if let Some((kept, generation)) = keep.filter(|_| head.starts_with("HTTP/1.1 204")) {
            kept.put(generation, stream);
        }
        Ok(false)
    };
    tokio::time::timeout(timeout, asked).await.unwrap_or_else(|_| Err("Прокси не ответил вовремя".into()))
}

/// Взгляд на выход прокси: новое соединение, страна и адрес без TLS.
pub async fn glance(way: &Way, source: &Source, timeout: Duration) -> Seen {
    let asked = async {
        let Ok(stream) = way.tunnel(&source.host, source.port, timeout).await else { return Seen::Refused };
        match question(stream, source, true).await {
            Some(Answer { country, ip, .. }) => Seen::Exit { country, ip },
            None => Seen::Nothing,
        }
    };
    tokio::time::timeout(timeout, asked).await.unwrap_or(Seen::Refused)
}

async fn head_of(stream: &mut Box<dyn Stream>, request: &str) -> Result<String, String> {
    let closed = |e: std::io::Error| format!("Прокси закрыл соединение: {e}");
    stream.write_all(request.as_bytes()).await.map_err(closed)?;
    stream.flush().await.map_err(closed)?;
    let mut head = Vec::new();
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > HEAD_LIMIT || stream.read_buf(&mut head).await.map_err(closed)? == 0 {
            return Err("Прокси не ответил".into());
        }
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    head.starts_with("HTTP/1.").then_some(head).ok_or_else(|| "Прокси прислал странный ответ".into())
}

/// Один вопрос о стране, по туннелю `ready`, если он уже открыт.
async fn ask(way: Way, source: Source, ai: bool, ready: Option<Ready>, timeout: Duration) -> Option<Answer> {
    let asked = async {
        let stream = match ready {
            Some(ready) => ready.stream,
            None => way.tunnel(&source.host, source.port, timeout).await.ok()?,
        };
        question(stream, &source, ai).await
    };
    tokio::time::timeout(timeout, asked).await.ok().flatten()
}

async fn question(mut stream: Box<dyn Stream>, source: &Source, ai: bool) -> Option<Answer> {
    if source.tls {
        stream = tls(stream, &source.host).await.ok()?;
    }
    let request = format!("GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {AGENT}\r\nAccept: */*\r\nConnection: close\r\n\r\n", source.path, source.host);
    stream.write_all(request.as_bytes()).await.ok()?;
    stream.flush().await.ok()?;
    let reply = read_reply(&mut stream).await;
    parse(source.kind, &String::from_utf8_lossy(&reply), ai, &source.host)
}

/// Ответ до закрытия соединения, но не длиннее заголовков и `BODY_LIMIT` тела.
async fn read_reply(stream: &mut Box<dyn Stream>) -> Vec<u8> {
    let mut reply = Vec::with_capacity(4096);
    let mut body_at = None;
    while body_at.map_or(reply.len() < HEAD_LIMIT, |at| reply.len() < at + BODY_LIMIT) {
        // сервер может оборвать TLS без прощания: прочитанное всё равно годится
        match stream.read_buf(&mut reply).await {
            Ok(0) | Err(_) => break,
            Ok(_) => body_at = body_at.or_else(|| reply.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4)),
        }
    }
    reply.truncate(body_at.map_or(HEAD_LIMIT, |at| at + BODY_LIMIT));
    reply
}

/// Разбирает ответ службы целиком, с заголовками.
fn parse(kind: SourceKind, reply: &str, ai: bool, from: &str) -> Option<Answer> {
    let (head, body) = reply.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_string() };
    let line = |key: &str| body.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string();
    let (country, ip) = match kind {
        SourceKind::Trace => (line("loc="), line("ip=")),
        SourceKind::Text => (body.trim().to_string(), String::new()),
        SourceKind::Json => {
            let v: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
            let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
            // у ipwho.is в «country» название, а код — в «country_code»
            let code = if v["country_code"].is_string() { "country_code" } else { "country" };
            (text(code), text("ip"))
        }
    };
    Some(Answer { ai, from: from.into(), country: code(&country)?, ip })
}

fn dechunk(mut body: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = body.split_once("\r\n") {
        let size = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        let Some(chunk) = rest.get(..size).filter(|_| size > 0) else { break };
        out.push_str(chunk);
        body = rest[size..].strip_prefix("\r\n").unwrap_or("");
    }
    out
}

/// Сколько ждать одну службу, прежде чем спросить и вторую.
const ASK_ANOTHER: Duration = Duration::from_millis(1200);

/// Опрос о стране, каждый раз по новому соединению (`ready` только что открыла проба). Дешёвый (`full` = false) — одна
/// служба на адресе сервиса ИИ, по очереди, а если она задумалась или не ответила, то и вторая. Полный — обе сразу (после
/// первого ответа вторую ждём недолго), а если не назвала ни одна, то остальные по одной до первого ответа.
pub async fn survey(way: &Way, targets: &Targets, full: bool, turn: usize, mut ready: Option<Ready>, timeout: Duration) -> Vec<Answer> {
    let mut asking = JoinSet::new();
    let ai: Vec<&Source> = match (full, targets.ai.len()) {
        (false, n) if n > 0 => vec![&targets.ai[turn % n]],
        _ => targets.ai.iter().collect(),
    };
    for source in ai {
        let ready = ready.take_if(|r| source.tls && r.host == source.host && r.port == source.port);
        asking.spawn(ask(way.clone(), source.clone(), true, ready, timeout));
    }
    if !full {
        // нужен один ответ, и поскорее: его ждёт новое соединение
        let first = tokio::time::timeout(ASK_ANOTHER, asking.join_next()).await;
        if let Ok(Some(Ok(Some(answer)))) = first {
            return vec![answer];
        }
        if targets.ai.len() > 1 {
            asking.spawn(ask(way.clone(), targets.ai[(turn + 1) % targets.ai.len()].clone(), true, None, timeout));
        }
        while let Some(next) = asking.join_next().await {
            if let Ok(Some(answer)) = next {
                return vec![answer];
            }
        }
        return vec![];
    }
    let mut answers: Vec<Answer> = vec![];
    let mut patience: Option<tokio::time::Instant> = None;
    loop {
        let next = match patience {
            Some(at) => match tokio::time::timeout_at(at, asking.join_next()).await {
                Ok(next) => next,
                Err(_) => break,
            },
            None => asking.join_next().await,
        };
        let Some(next) = next else { break };
        if let Ok(Some(answer)) = next {
            patience.get_or_insert_with(|| tokio::time::Instant::now() + Duration::from_millis(1500));
            answers.push(answer);
        }
    }
    if answers.is_empty() {
        for source in &targets.others {
            if let Some(answer) = ask(way.clone(), source.clone(), false, None, timeout).await {
                answers.push(answer);
                break;
            }
        }
    }
    answers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(country: &str, ip: &str) -> Option<Answer> {
        Some(Answer { ai: true, from: "x".into(), country: country.into(), ip: ip.into() })
    }

    #[test]
    fn answers_of_every_kind_are_read() {
        let ok = "HTTP/1.1 200 OK\r\n\r\n";
        assert_eq!(parse(SourceKind::Trace, &format!("{ok}fl=1\nip=192.0.2.7\nloc=DE\ntls=TLSv1.3\n"), true, "x"), answer("DE", "192.0.2.7"));
        assert_eq!(parse(SourceKind::Text, &format!("{ok}nl\n"), true, "x"), answer("NL", ""));
        assert_eq!(parse(SourceKind::Json, &format!("{ok}{{\"ip\":\"192.0.2.7\",\"country\":\"US\"}}"), true, "x"), answer("US", "192.0.2.7"));
        let ipwho = format!("{ok}{{\"ip\":\"192.0.2.7\",\"country\":\"Germany\",\"country_code\":\"DE\"}}");
        assert_eq!(parse(SourceKind::Json, &ipwho, true, "x"), answer("DE", "192.0.2.7"));
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nFR\n\r\n0\r\n\r\n";
        assert_eq!(parse(SourceKind::Text, chunked, true, "x"), answer("FR", ""));
        for bad in ["HTTP/1.1 403 Forbidden\r\n\r\nloc=DE\n", "HTTP/1.1 200 OK\r\n\r\nloc=XX\n", "garbage"] {
            assert_eq!(parse(SourceKind::Trace, bad, true, "x"), None, "{bad}");
        }
    }

    /// Пробы с заданными ответами: через сколько мс и что. Возвращает итог, сколько раз засомневались и сколько мс это заняло.
    async fn run(answers: &[(u64, Result<u64, bool>)], patience: Patience, heard: bool) -> (Result<u64, String>, u32, u64) {
        let (doubts, started) = (std::cell::Cell::new(0), tokio::time::Instant::now());
        let probe = |i: usize| {
            let (ms, answer) = answers[i.min(answers.len() - 1)];
            async move {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                answer.map(|id| Reply::Opened(id, None)).map_err(|answered| Refusal { why: format!("отказ {i}"), answered })
            }
        };
        let result = race(probe, patience, || doubts.set(doubts.get() + 1), |_| heard).await;
        let id = result.map(|r| if let Reply::Opened(id, _) = r { id } else { 0 }).map_err(|e| e.why);
        (id, doubts.get(), started.elapsed().as_millis() as u64)
    }

    fn patience(late: u64, again: u64, limit: u64, forgive: u64) -> Patience {
        let ms = Duration::from_millis;
        Patience { late: ms(late), late_open: ms(late), again: ms(again), limit: ms(limit), forgive: ms(forgive) }
    }

    #[tokio::test(start_paused = true)]
    async fn the_second_probe_saves_a_silent_or_refused_first_one() {
        const NEVER: u64 = 60_000;
        let p = patience(50, 100, 1_000, 0);
        let (id, doubts, _) = run(&[(0, Ok(1))], p, false).await;
        assert_eq!((id, doubts), (Ok(1), 0));
        let (id, doubts, took) = run(&[(0, Err(false)), (0, Ok(2))], p, false).await;
        assert_eq!((id, doubts), (Ok(2), 1));
        assert!(took < 50, "вторая проба после отказа — сразу: {took}");
        let (id, doubts, took) = run(&[(NEVER, Ok(1)), (0, Ok(2))], p, false).await;
        assert_eq!((id, doubts), (Ok(2), 1));
        assert!((50..150).contains(&took), "{took}");
        // первая задумалась, вторая отказана, а ответила всё-таки первая
        assert_eq!(run(&[(120, Ok(1)), (0, Err(false)), (NEVER, Ok(3))], p, false).await.0, Ok(1));
        // отказ двух адресов — это отказ прокси, и ждать срока незачем
        let (id, _, took) = run(&[(0, Err(false)), (0, Err(true))], p, false).await;
        assert_eq!(id, Err("отказ 0".into()));
        assert!(took < 50, "{took}");
        let (id, _, took) = run(&[(NEVER, Ok(1))], patience(50, 100, 300, 0), false).await;
        assert!(id.is_err() && (300..450).contains(&took), "общее молчание — до срока: {took}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_hunt_keeps_trying_until_the_proxy_is_back() {
        // порт закрыт, прокси поднимается к пятой попытке
        let refused = (0, Err(false));
        let (id, _, took) = run(&[refused, refused, refused, refused, (0, Ok(5))], patience(50, 50, 1_000, 1_000), false).await;
        assert_eq!(id, Ok(5));
        assert!((180..500).contains(&took), "{took}");
        // прокси отвечает отказом сам: так часто его не спрашивать
        let count = std::cell::Cell::new(0);
        let probe = |_| {
            count.set(count.get() + 1);
            async { Err(Refusal { why: "407".into(), answered: true }) }
        };
        assert!(race(probe, patience(50, 50, 500, 500), || {}, |_| false).await.is_err());
        assert_eq!(count.get(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn data_of_real_connections_answers_for_a_slow_probe() {
        let (id, doubts, _) = run(&[(60_000, Ok(1))], patience(50, 50, 200, 0), true).await;
        assert_eq!((id, doubts), (Ok(0), 0));
        // а отказ остаётся отказом
        assert!(run(&[(0, Err(false))], patience(50, 50, 200, 0), true).await.0.is_err());
    }

    #[test]
    fn suspicion_follows_the_usual_delay_and_its_spread() {
        let mut r = Rhythm::default();
        assert_eq!(r.late(), Duration::from_millis(500), "пока не измерено");
        (0..50).for_each(|_| r.note(20));
        assert_eq!(r.late(), Duration::from_millis(100));
        let mut r = Rhythm::default();
        (0..50).for_each(|_| r.note(250));
        assert_eq!(r.late(), Duration::from_millis(375));
        let mut r = Rhythm::default();
        (0..50).for_each(|i| r.note(if i % 2 == 0 { 50 } else { 250 }));
        assert!(r.late() > Duration::from_millis(400), "{:?}", r.late());
    }

    #[test]
    fn a_slow_beat_is_not_a_refusal_of_port_80() {
        let proxy = |text| crate::proxy::parse_proxy(text).unwrap();
        let (a, b) = (proxy("192.0.2.1:8080"), proxy("192.0.2.2:8080"));
        let kept = Kept::default();
        // по порту 80 ещё не отвечал: и молчание, и отказ в счёт, но не с одного раза
        kept.note(&a, None);
        assert_eq!(kept.dear(&a), Dear::Never);
        kept.note(&a, Some(false));
        assert_eq!((kept.dear(&a), kept.dear(&b)), (Dear::Always, Dear::Never));
        // другой прокси начинает с чистого листа; ответивший однажды может и задуматься
        kept.note(&b, Some(true));
        kept.note(&b, None);
        kept.note(&b, None);
        assert_eq!((kept.dear(&b), kept.dear(&a)), (Dear::Never, Dear::Never));
        kept.note(&b, Some(false));
        kept.note(&b, Some(false));
        assert_eq!(kept.dear(&b), Dear::Always, "а отказ остаётся отказом");
        // закрывает простаивающие: дорого, только когда пробы редкие
        (0..3).for_each(|_| kept.slept(&a, Duration::from_secs(5), false));
        assert_eq!(kept.dear(&a), Dear::Rare);
        kept.slept(&a, Duration::from_secs(5), true);
        assert_eq!(kept.dear(&a), Dear::Never);
    }

    /// Настоящие службы через настоящий прокси. Адрес выхода не печатается.
    /// AIROUTE_TEST_PROXY=http://127.0.0.1:18765 cargo test -p airoute-core real_services -- --ignored --nocapture
    #[tokio::test]
    #[ignore = "нужны сеть и прокси"]
    async fn real_services_name_the_country() {
        let proxy = std::env::var("AIROUTE_TEST_PROXY").expect("AIROUTE_TEST_PROXY");
        let way = Way { entry: ProxyEntry { id: "x".into(), name: "x".into(), proxy: crate::proxy::parse_proxy(&proxy).unwrap() }, ports: Ports::default() };
        let targets = Targets::default();
        let mut silent = vec![];
        for source in targets.ai.iter().chain(&targets.others) {
            let started = Instant::now();
            let answer = ask(way.clone(), source.clone(), true, None, Duration::from_secs(10)).await;
            println!("{:22} {:?} {} мс", source.host, answer.as_ref().map(|a| &a.country), started.elapsed().as_millis());
            if answer.is_none() {
                silent.push(&source.host);
            }
        }
        // сколько ждёт новое соединение: сам туннель и ответ о стране, спрошенный одновременно с ним
        for turn in 0..6 {
            let started = Instant::now();
            let timed = |ms: Instant| ms.elapsed().as_millis();
            let tunnel = async { way.tunnel("api.anthropic.com", 443, Duration::from_secs(10)).await.map(|_| timed(started)) };
            let country = async { (survey(&way, &targets, false, turn, None, Duration::from_secs(6)).await.len(), timed(started)) };
            println!("туннель и страна, мс: {:?}", tokio::join!(tunnel, country));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        for _ in 0..3 {
            let started = Instant::now();
            let seen = glance(&way, &targets.glance, Duration::from_secs(5)).await;
            println!("взгляд {:?} {} мс", matches!(seen, Seen::Exit { .. }), started.elapsed().as_millis());
        }
        assert!(silent.is_empty(), "не ответили: {silent:?}");
    }
}
