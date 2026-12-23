//! Вопросы к прокси и службам. Всё идёт прямо через выбранный прокси, мимо релея и его заслонки.

use super::country::{code, Answer};
use crate::config::ProxyEntry;
use crate::proxy::Kind;
use crate::relay::{open_tunnel, tls, Stream};
use crate::singbox::Ports;
use std::future::Future;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinSet;

const AGENT: &str = "Mozilla/5.0 (AIRoute)";
const ANSWER_LIMIT: u64 = 16 * 1024;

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
    /// Для VLESS туннель «открывается» ещё до связи с сервером, поэтому нужен настоящий ответ: адрес и путь без TLS.
    pub plain: [(String, u16, String); 2],
    /// Службы на тех же адресах, что и сервисы ИИ: им виден тот же выход.
    pub ai: Vec<Source>,
    /// Независимые службы.
    pub others: Vec<Source>,
}

impl Default for Targets {
    fn default() -> Self {
        use SourceKind::*;
        let empty = "/generate_204";
        Targets {
            live: [("api.anthropic.com".into(), 443), ("www.gstatic.com".into(), 443)],
            plain: [("www.gstatic.com".into(), 80, empty.into()), ("cp.cloudflare.com".into(), 80, empty.into())],
            ai: vec![Source::https("claude.ai", "/cdn-cgi/trace", Trace), Source::https("chatgpt.com", "/cdn-cgi/trace", Trace)],
            others: vec![
                Source::https("www.cloudflare.com", "/cdn-cgi/trace", Trace),
                Source::https("ipinfo.io", "/country", Text),
                Source::https("api.country.is", "/", Json),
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
        while self.entry.proxy.kind() == Kind::Vless && self.ports.starting(&self.entry.id) && started.elapsed() < Duration::from_secs(10) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        open_tunnel(&self.entry.proxy, &self.ports, &self.entry.id, &format!("{host}:{port}"), timeout).await
    }
}

/// Соединение с сервером VLESS, оставленное открытым: новое на каждый вопрос стоило бы полного рукопожатия.
pub type Kept = tokio::sync::Mutex<Option<(String, Box<dyn Stream>)>>;

/// Проверка живости. Если первая цель молчит дольше `hedge` или отказала, зовёт `doubt` и спрашивает вторую,
/// независимую: отказ одного сайта — не отказ прокси. Ответ — за сколько миллисекунд ответили.
pub async fn alive(way: &Way, targets: &Targets, kept: &Kept, timeout: Duration, hedge: Duration, doubt: impl FnOnce()) -> Result<u64, String> {
    let one = |i: usize| async move {
        let started = Instant::now();
        let asked = async {
            if way.entry.proxy.kind() == Kind::Vless {
                pulse(way, &targets.plain[i], kept, timeout).await
            } else {
                let (host, port) = &targets.live[i];
                way.tunnel(host, *port, timeout).await.map(drop)
            }
        };
        asked.await.map(|()| started.elapsed().as_millis() as u64)
    };
    either(one(0), || one(1), hedge, doubt).await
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

/// Маленький запрос по уже открытому соединению, а если его нет или оно оборвалось — по новому.
async fn pulse(way: &Way, (host, port, path): &(String, u16, String), kept: &Kept, timeout: Duration) -> Result<(), String> {
    let key = format!("{} {} {host}", way.entry.id, way.entry.proxy.pass);
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {AGENT}\r\n\r\n");
    let asked = async {
        let mut slot = kept.lock().await;
        if let Some((for_key, mut stream)) = slot.take() {
            if for_key == key && head_of(&mut stream, &request).await.is_ok() {
                *slot = Some((for_key, stream));
                return Ok(());
            }
        }
        let mut stream = way.tunnel(host, *port, timeout).await?;
        let head = head_of(&mut stream, &request).await?;
        // ответ с телом оставил бы его в соединении
        if head.starts_with("HTTP/1.1 204") {
            *slot = Some((key.clone(), stream));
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
        if head.len() as u64 > ANSWER_LIMIT || stream.read_buf(&mut head).await.map_err(closed)? == 0 {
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
        let mut reply = Vec::new();
        let mut limited = stream.take(ANSWER_LIMIT);
        // сервер может оборвать TLS без прощания: прочитанное всё равно годится
        let _ = limited.read_to_end(&mut reply).await;
        parse(source.kind, &String::from_utf8_lossy(&reply), ai)
    };
    tokio::time::timeout(timeout, asked).await.ok().flatten()
}

/// Разбирает ответ службы целиком, с заголовками.
fn parse(kind: SourceKind, reply: &str, ai: bool) -> Option<Answer> {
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
            (text("country"), text("ip"))
        }
    };
    Some(Answer { ai, country: code(&country)?, ip })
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

/// Опрос о стране. Дешёвый (`full` = false) — одна служба на адресе сервиса ИИ, по очереди. Полный — все сразу;
/// после первого ответа от адреса ИИ остальных ждём недолго.
pub async fn survey(way: &Way, targets: &Targets, full: bool, turn: usize, timeout: Duration) -> Vec<Answer> {
    let mut asking = JoinSet::new();
    let ai: Vec<&Source> = match (full, targets.ai.len()) {
        (false, n) if n > 0 => vec![&targets.ai[turn % n]],
        _ => targets.ai.iter().collect(),
    };
    for source in ai {
        asking.spawn(ask(way.clone(), source.clone(), true, timeout));
    }
    if full {
        for source in &targets.others {
            asking.spawn(ask(way.clone(), source.clone(), false, timeout));
        }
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
            if answer.ai && patience.is_none() {
                patience = Some(tokio::time::Instant::now() + Duration::from_millis(1500));
            }
            answers.push(answer);
        }
    }
    answers
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(country: &str, ip: &str) -> Option<Answer> {
        Some(Answer { ai: true, country: country.into(), ip: ip.into() })
    }

    #[test]
    fn answers_of_every_kind_are_read() {
        let ok = "HTTP/1.1 200 OK\r\n\r\n";
        assert_eq!(parse(SourceKind::Trace, &format!("{ok}fl=1\nip=192.0.2.7\nloc=DE\ntls=TLSv1.3\n"), true), answer("DE", "192.0.2.7"));
        assert_eq!(parse(SourceKind::Text, &format!("{ok}nl\n"), true), answer("NL", ""));
        assert_eq!(parse(SourceKind::Json, &format!("{ok}{{\"ip\":\"192.0.2.7\",\"country\":\"US\"}}"), true), answer("US", "192.0.2.7"));
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nFR\n\r\n0\r\n\r\n";
        assert_eq!(parse(SourceKind::Text, chunked, true), answer("FR", ""));
        for bad in ["HTTP/1.1 403 Forbidden\r\n\r\nloc=DE\n", "HTTP/1.1 200 OK\r\n\r\nloc=XX\n", "garbage"] {
            assert_eq!(parse(SourceKind::Trace, bad, true), None, "{bad}");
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
}
