//! Вопросы к прокси и службам. Всё идёт прямо через выбранный прокси, мимо релея и его заслонки.

use super::country::{code, Answer};
use crate::config::ProxyEntry;
use crate::lock;
use crate::proxy::Proxy;
use crate::relay::{probe_tunnel, tls, Stream};
use crate::singbox::Ports;
use std::future::Future;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
        }
    }
}

/// Через что спрашивать.
#[derive(Clone)]
pub struct Way {
    pub entry: ProxyEntry,
    pub ports: Ports,
}

impl Way {
    async fn tunnel(&self, host: &str, port: u16, timeout: Duration) -> Result<Box<dyn Stream>, String> {
        let started = Instant::now();
        // sing-box ещё поднимается — это не отказ прокси
        while self.entry.proxy.via_singbox() && self.ports.starting(&self.entry.id) && started.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        probe_tunnel(&self.entry.proxy, &self.ports, &self.entry.id, &format!("{host}:{port}"), timeout).await
    }
}

/// Что проверка живости помнит об активном прокси: открытое соединение, по которому бьётся «сердце», и пускает ли
/// прокси на порт 80, без которого это соединение не открыть.
#[derive(Default)]
pub struct Kept(std::sync::Mutex<Memory>);

/// Открытое соединение и когда оно открыто.
type Open = (Box<dyn Stream>, Instant);

#[derive(Default)]
struct Memory {
    /// Растёт, когда прежнее соединение больше не годится: проба, начатая раньше, своё не оставит.
    generation: u64,
    stream: Option<Open>,
    /// О каком прокси то, что ниже: отвечал ли он по порту 80 и сколько раз подряд не ответил там, где туннель открылся.
    proxy: Option<Proxy>,
    answered: bool,
    refusals: u8,
}

/// Одна потеря пакета ещё не отказ прокси от порта 80.
const REFUSALS: u8 = 2;

impl Kept {
    /// Другой прокси, другая сеть, сон, обрыв: открытое соединение закрывается.
    pub fn forget(&self) {
        let mut memory = lock(&self.0);
        memory.generation += 1;
        memory.stream = None;
    }

    fn take(&self) -> (u64, Option<Open>) {
        let mut memory = lock(&self.0);
        (memory.generation, memory.stream.take())
    }

    fn put(&self, generation: u64, stream: Box<dyn Stream>, born: Instant) {
        let mut memory = lock(&self.0);
        if memory.generation == generation {
            memory.stream = Some((stream, born));
        }
    }

    fn open(&self) -> bool {
        lock(&self.0).stream.is_some()
    }

    /// Открытое соединение отвечает и тогда, когда новые прокси уже не пускает (407, 502): раз в `age`
    /// открываем взамен новое. false — новое не открылось.
    pub async fn renew(&self, way: &Way, (host, port, _): &(String, u16, String), age: Duration, timeout: Duration) -> bool {
        let generation = {
            let mut memory = lock(&self.0);
            let generation = memory.generation;
            match &mut memory.stream {
                // срок отсчитывается заново сразу: вторая такая же попытка рядом не нужна
                Some((_, born)) if born.elapsed() >= age => *born = Instant::now(),
                _ => return true,
            }
            generation
        };
        let Ok(stream) = way.tunnel(host, *port, timeout).await else { return false };
        self.put(generation, stream, Instant::now());
        true
    }

    /// Прокси не пускает на порт 80: пробы идут туннелями.
    pub fn refuses(&self, proxy: &Proxy) -> bool {
        let memory = lock(&self.0);
        memory.proxy.as_ref() == Some(proxy) && memory.refusals >= REFUSALS
    }

    /// Туннель открылся, а удар сердца: ответил (`Some(true)`), получил отказ или всё ещё молчит (`None`). Молчание
    /// прокси, который по порту 80 уже отвечал, — задержка, а не отказ.
    fn note(&self, proxy: &Proxy, beat: Option<bool>) {
        let mut memory = lock(&self.0);
        if memory.proxy.as_ref() != Some(proxy) {
            memory.proxy = Some(proxy.clone());
            (memory.answered, memory.refusals) = (false, 0);
        }
        match beat {
            Some(true) => (memory.answered, memory.refusals) = (true, 0),
            None if memory.answered => {}
            _ => memory.refusals = memory.refusals.saturating_add(1),
        }
    }
}

/// Проверка живости. Если первая проба молчит дольше `hedge` или отказала, зовёт `doubt` и начинает вторую, по новому
/// туннелю к другому адресу: отказ одного сайта — не отказ прокси. Срок `timeout` у них общий. Ответ — за сколько
/// миллисекунд ответили.
///
/// С `kept` (активный прокси) первая проба — маленький запрос по открытому соединению. Без него, а также когда прокси не
/// пускает на порт 80, — туннель; через sing-box туннель «открывается» ещё до связи с сервером, там запрос всегда.
pub async fn alive(way: &Way, targets: &Targets, kept: Option<&Kept>, timeout: Duration, hedge: Duration, doubt: impl FnOnce()) -> Result<u64, String> {
    let singbox = way.entry.proxy.via_singbox();
    let kept = kept.filter(|k| singbox || !k.refuses(&way.entry.proxy));
    // задержки меряются по открытому соединению (один круг), а новому нужно три
    let hedge = if kept.is_some_and(|k| !singbox && !k.open()) { hedge + hedge / 2 } else { hedge };
    let deadline = Instant::now() + timeout;
    let beat = OnceLock::new();
    let beat = &beat;
    let one = |i: usize| async move {
        let started = Instant::now();
        let left = deadline.saturating_duration_since(started);
        let asked = async {
            match kept {
                Some(kept) if i == 0 => {
                    let answer = pulse(way, &targets.plain[0], Some(kept), left).await;
                    // по истечении срока это молчание, а не отказ
                    if answer.is_ok() || Instant::now() < deadline {
                        let _ = beat.set(answer.is_ok());
                    }
                    answer
                }
                _ if singbox => pulse(way, &targets.plain[i], None, left).await,
                _ => {
                    // после удара сердца вторая проба — первый туннель: у него и удара разные адреса
                    let (host, port) = &targets.live[if kept.is_some() { 0 } else { i }];
                    way.tunnel(host, *port, left).await.map(drop)
                }
            }
        };
        asked.await.map(|()| started.elapsed().as_millis() as u64)
    };
    let result = either(one(0), || one(1), hedge, doubt).await;
    if let Some(kept) = kept.filter(|_| !singbox && result.is_ok()) {
        kept.note(&way.entry.proxy, beat.get().copied());
    }
    result
}

/// Первый удачный из двух: второй начинается, когда первый отказал или задумался.
async fn either<B: Future<Output = Result<u64, String>>>(
    first: impl Future<Output = Result<u64, String>>,
    second: impl FnOnce() -> B,
    hedge: Duration,
    doubt: impl FnOnce(),
) -> Result<u64, String> {
    let mut first = std::pin::pin!(first);
    match tokio::time::timeout(hedge, &mut first).await {
        Ok(Ok(ms)) => Ok(ms),
        Ok(Err(why)) => {
            doubt();
            second().await.map_err(|_| why)
        }
        Err(_) => {
            doubt();
            let mut second = std::pin::pin!(second());
            tokio::select! {
                a = &mut first => match a {
                    Ok(ms) => Ok(ms),
                    Err(why) => second.await.map_err(|_| why),
                },
                b = &mut second => match b {
                    Ok(ms) => Ok(ms),
                    Err(_) => first.await,
                },
            }
        }
    }
}

/// Маленький запрос по открытому соединению из `kept`, а если его нет или оно оборвалось — по новому.
async fn pulse(way: &Way, (host, port, path): &(String, u16, String), kept: Option<&Kept>, timeout: Duration) -> Result<(), String> {
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {AGENT}\r\n\r\n");
    let asked = async {
        let (generation, open) = kept.map_or((0, None), Kept::take);
        if let Some((mut stream, born)) = open {
            if head_of(&mut stream, &request).await.is_ok() {
                if let Some(kept) = kept {
                    kept.put(generation, stream, born);
                }
                return Ok(());
            }
        }
        let born = Instant::now();
        let mut stream = way.tunnel(host, *port, timeout).await?;
        let head = head_of(&mut stream, &request).await?;
        // ответ с телом оставил бы его в соединении
        if let Some(kept) = kept.filter(|_| head.starts_with("HTTP/1.1 204")) {
            kept.put(generation, stream, born);
        }
        Ok(())
    };
    tokio::time::timeout(timeout, asked).await.map_err(|_| "Прокси не ответил вовремя".to_string())?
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

/// Один вопрос о стране.
async fn ask(way: Way, source: Source, ai: bool, timeout: Duration) -> Option<Answer> {
    let asked = async {
        let mut stream = way.tunnel(&source.host, source.port, timeout).await.ok()?;
        if source.tls {
            stream = tls(stream, &source.host).await.ok()?;
        }
        let request = format!("GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {AGENT}\r\nAccept: */*\r\nConnection: close\r\n\r\n", source.path, source.host);
        stream.write_all(request.as_bytes()).await.ok()?;
        stream.flush().await.ok()?;
        let reply = read_reply(&mut stream).await;
        parse(source.kind, &String::from_utf8_lossy(&reply), ai, &source.host)
    };
    tokio::time::timeout(timeout, asked).await.ok().flatten()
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

/// Опрос о стране, каждый раз по новому соединению. Дешёвый (`full` = false) — одна служба на адресе сервиса ИИ,
/// по очереди, а если она задумалась или не ответила, то и вторая. Полный — обе сразу (после первого ответа вторую ждём недолго), а если не назвала ни одна, то
/// остальные по одной до первого ответа.
pub async fn survey(way: &Way, targets: &Targets, full: bool, turn: usize, timeout: Duration) -> Vec<Answer> {
    let mut asking = JoinSet::new();
    let ai: Vec<&Source> = match (full, targets.ai.len()) {
        (false, n) if n > 0 => vec![&targets.ai[turn % n]],
        _ => targets.ai.iter().collect(),
    };
    for source in ai {
        asking.spawn(ask(way.clone(), source.clone(), true, timeout));
    }
    if !full {
        // нужен один ответ, и поскорее: его ждёт новое соединение
        let first = tokio::time::timeout(ASK_ANOTHER, asking.join_next()).await;
        if let Ok(Some(Ok(Some(answer)))) = first {
            return vec![answer];
        }
        if targets.ai.len() > 1 {
            asking.spawn(ask(way.clone(), targets.ai[(turn + 1) % targets.ai.len()].clone(), true, timeout));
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
            if let Some(answer) = ask(way.clone(), source.clone(), false, timeout).await {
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

    #[tokio::test]
    async fn the_second_target_saves_a_silent_or_refused_first_one() {
        let after = |ms: u64, result: Result<u64, &'static str>| async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            result.map_err(String::from)
        };
        let hedge = Duration::from_millis(50);
        let mut doubts = 0;
        assert_eq!(either(after(0, Ok(1)), || after(0, Ok(2)), hedge, || doubts += 1).await, Ok(1));
        assert_eq!(doubts, 0);
        assert_eq!(either(after(0, Err("a")), || after(0, Ok(2)), hedge, || doubts += 1).await, Ok(2));
        assert_eq!(either(after(5_000, Ok(1)), || after(0, Ok(2)), hedge, || doubts += 1).await, Ok(2));
        assert_eq!(either(after(100, Ok(1)), || after(0, Err("b")), hedge, || doubts += 1).await, Ok(1));
        assert_eq!(either(after(100, Err("a")), || after(0, Err("b")), hedge, || doubts += 1).await, Err("a".into()));
        assert_eq!(doubts, 4);
    }

    #[test]
    fn a_slow_beat_is_not_a_refusal_of_port_80() {
        let proxy = |text| crate::proxy::parse_proxy(text).unwrap();
        let (a, b) = (proxy("192.0.2.1:8080"), proxy("192.0.2.2:8080"));
        let kept = Kept::default();
        // по порту 80 ещё не отвечал: и молчание, и отказ в счёт, но не с одного раза
        kept.note(&a, None);
        assert!(!kept.refuses(&a));
        kept.note(&a, Some(false));
        assert!(kept.refuses(&a) && !kept.refuses(&b));
        // другой прокси начинает с чистого листа; ответивший однажды может и задуматься
        kept.note(&b, Some(true));
        kept.note(&b, None);
        kept.note(&b, None);
        assert!(!kept.refuses(&b) && !kept.refuses(&a));
        kept.note(&b, Some(false));
        kept.note(&b, Some(false));
        assert!(kept.refuses(&b), "а отказ остаётся отказом");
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
            let answer = ask(way.clone(), source.clone(), true, Duration::from_secs(10)).await;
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
            let country = async { (survey(&way, &targets, false, turn, Duration::from_secs(6)).await.len(), timed(started)) };
            println!("туннель и страна, мс: {:?}", tokio::join!(tunnel, country));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        for _ in 0..3 {
            println!("живость {:?}", alive(&way, &targets, Some(&Kept::default()), Duration::from_secs(5), Duration::from_millis(500), || {}).await);
        }
        assert!(silent.is_empty(), "не ответили: {silent:?}");
    }
}
