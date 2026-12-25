//! Настоящая сеть вокруг SSH: проверка прокси временным sing-box, скачивание архива для сервера
//! и обход через уже работающий прокси.

use super::{Candidate, Fail, Health, World};
use crate::config::ProxyEntry;
use crate::link::country::{self, Answer, Verdict};
use crate::link::Targets;
use crate::lock;
use crate::proxy::{parse_proxy, Kind};
use crate::relay::{open_tunnel, Stream};
use crate::singbox::{Ports, SingBox};
use airoute_contract::{ServerProgress, ServerStep};
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::{sleep, timeout};

/// Сколько данных должно пройти через новый прокси: заморозка TCP обрывает связь на первых десятках килобайт,
/// и одно рукопожатие этого не показывает.
const ENOUGH: usize = 1 << 20;
const CONNECT: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(15);
/// Пауза в потоке, после которой он считается оборванным.
const STALL: Duration = Duration::from_secs(10);
const ARCHIVE_LIMIT: usize = 100 << 20;

pub struct Network {
    pub singbox: Option<PathBuf>,
    /// Прокси, который уже работает, и порты sing-box релея.
    pub via: Option<(ProxyEntry, Ports)>,
    pub on_progress: Box<dyn Fn(ServerProgress) + Send + Sync>,
    /// Где сервер узнаёт свою страну: те же адреса, что у датчика связи.
    pub trace: Vec<String>,
    /// Откуда качать проверочные данные, по очереди.
    pub blobs: Vec<String>,
}

fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().connect_timeout(CONNECT).user_agent("Mozilla/5.0 (AIRoute)")
}

/// Клиент через местный вход временного sing-box. Переменные окружения на выбор пути не влияют.
fn through(port: u16) -> Result<reqwest::Client, Fail> {
    let check = |e: reqwest::Error| Fail::Check(e.to_string());
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{port}")).map_err(check)?;
    builder().proxy(proxy).redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(45)).build().map_err(check)
}

/// Дожидается порта прокси в sing-box; сам sing-box о неудаче отмечает в тех же портах.
async fn started(ports: &Ports, id: &str) -> Result<u16, Fail> {
    for _ in 0..200 {
        if let Some(port) = lock(ports).get(id).copied() {
            return Ok(port);
        }
        if !ports.starting(id) {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    Err(Fail::Check("sing-box не запустился".into()))
}

/// Читает ответ, пока не наберётся `limit` байт; молчание дольше `STALL` — обрыв.
async fn read_up_to(response: &mut reqwest::Response, limit: usize, mut on_chunk: impl FnMut(&[u8])) -> Result<usize, usize> {
    let mut got = 0;
    while got < limit {
        match timeout(STALL, response.chunk()).await {
            Ok(Ok(Some(chunk))) => {
                got += chunk.len();
                on_chunk(&chunk);
            }
            Ok(Ok(None)) => break,
            _ => return Err(got),
        }
    }
    Ok(got)
}

impl Network {
    pub fn new(singbox: Option<PathBuf>, via: Option<(ProxyEntry, Ports)>, on_progress: Box<dyn Fn(ServerProgress) + Send + Sync>) -> Network {
        Network {
            singbox,
            via,
            on_progress,
            trace: Targets::default().ai.iter().map(|s| format!("https://{}{}", s.host, s.path)).collect(),
            blobs: vec![
                "https://speed.cloudflare.com/__down?bytes=1048576".into(),
                "https://dl-cdn.alpinelinux.org/alpine/v3.25/releases/x86_64/alpine-minirootfs-3.25.1-x86_64.tar.gz".into(),
            ],
        }
    }

    /// `Ok` — мегабайт прошёл; иначе сколько байт успело прийти.
    async fn pass(&self, client: &reqwest::Client) -> Result<(), usize> {
        let mut most = 0;
        for url in &self.blobs {
            let Ok(Ok(mut response)) = timeout(ANSWER, client.get(url).send()).await else { continue };
            if !response.status().is_success() {
                continue;
            }
            match read_up_to(&mut response, ENOUGH, |_| {}).await {
                Ok(got) if got >= ENOUGH => return Ok(()),
                // поток оборвался на полпути: другой источник этого не исправит
                Err(got) if got > 0 => return Err(got),
                Ok(got) | Err(got) => most = most.max(got),
            }
        }
        Err(most)
    }

    async fn exit_country(&self, client: &reqwest::Client) -> Verdict {
        let mut answers = vec![];
        for url in &self.trace {
            let asked = async { client.get(url).send().await?.error_for_status()?.text().await };
            let Ok(Ok(body)) = timeout(ANSWER, asked).await else { continue };
            if let Some(country) = body.lines().find_map(|l| l.strip_prefix("loc=")).and_then(country::code) {
                answers.push(Answer { ai: true, from: url.clone(), country, ip: String::new() });
            }
        }
        country::judge(&answers)
    }

    async fn fetch(&self, client: reqwest::Client, url: &str) -> Option<Vec<u8>> {
        let mut response = timeout(ANSWER, client.get(url).send()).await.ok()?.ok()?.error_for_status().ok()?;
        let total = response.content_length().unwrap_or(0) as usize;
        let mut data = Vec::new();
        let mut shown = 0;
        let read = read_up_to(&mut response, ARCHIVE_LIMIT, |chunk| {
            data.extend_from_slice(chunk);
            let percent = (data.len() * 100).checked_div(total).unwrap_or(0).min(100) as u8;
            if percent != shown {
                shown = percent;
                self.progress(ServerProgress { step: ServerStep::Download, percent: Some(percent) });
            }
        });
        let complete = read.await.is_ok() && (total == 0 || data.len() == total);
        complete.then_some(data)
    }

    /// Клиент через уже работающий прокси. SOCKS5 наш reqwest не умеет: для него остаётся прямой путь.
    fn via_client(&self) -> Option<reqwest::Client> {
        let (entry, ports) = self.via.as_ref()?;
        let p = &entry.proxy;
        let proxy = match p.kind() {
            Kind::Vless => reqwest::Proxy::all(format!("http://127.0.0.1:{}", *lock(ports).get(&entry.id)?)).ok()?,
            Kind::Http | Kind::Https => {
                let proxy = reqwest::Proxy::all(format!("{}://{}", p.scheme, p.addr())).ok()?;
                if p.user.is_empty() { proxy } else { proxy.basic_auth(&p.user, &p.pass) }
            }
            Kind::Socks5 => return None,
        };
        builder().proxy(proxy).build().ok()
    }
}

impl World for Network {
    fn progress(&self, progress: ServerProgress) {
        (self.on_progress)(progress);
    }

    async fn tunnel(&self, host: &str, port: u16) -> Option<Box<dyn Stream>> {
        let (entry, ports) = self.via.as_ref()?;
        let target = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
        open_tunnel(&entry.proxy, ports, &entry.id, &target, Duration::from_secs(20)).await.ok()
    }

    async fn download(&self, url: &str) -> Result<Vec<u8>, Fail> {
        if let Some(direct) = builder().no_proxy().build().ok() {
            if let Some(data) = self.fetch(direct, url).await {
                return Ok(data);
            }
        }
        match self.via_client() {
            Some(client) => self.fetch(client, url).await.ok_or(Fail::Download),
            None => Err(Fail::Download),
        }
    }

    async fn check(&self, candidate: &Candidate) -> Result<Health, Fail> {
        // Reality идёт по TCP: закрытый порт видно сразу. У Hysteria2 по UDP спросить нечем, кроме неё самой.
        let tcp = candidate.url.starts_with("vless://");
        if tcp && !matches!(timeout(CONNECT, tokio::net::TcpStream::connect((candidate.host.as_str(), candidate.port))).await, Ok(Ok(_))) {
            return Ok(Health::Silent);
        }
        let entry = |id: &str, url: &str| {
            let proxy = parse_proxy(url).map_err(Fail::Check)?;
            Ok::<_, Fail>(ProxyEntry { id: id.into(), name: "проверка".into(), proxy })
        };
        let entries = [entry("c0de1", &candidate.url)?, entry("c0de2", &candidate.wrong_url)?];
        // свой экземпляр: при выходе из функции, в том числе по отмене, процессы гасятся
        let singbox = SingBox::new(self.singbox.clone());
        let ports = Ports::default();
        if let Some(error) = singbox.sync(&entries, &ports).into_iter().next() {
            return Err(Fail::Check(error));
        }
        let good = through(started(&ports, &entries[0].id).await?)?;
        let wrong = through(started(&ports, &entries[1].id).await?)?;
        if let Err(got) = self.pass(&good).await {
            return Ok(if got > 0 || tcp { Health::Stalled } else { Health::Silent });
        }
        for url in &self.blobs {
            // любой ответ сайта, даже отказ, значит, что прокси нас пропустил
            if matches!(timeout(CONNECT, wrong.get(url).send()).await, Ok(Ok(_))) {
                return Ok(Health::Open);
            }
        }
        Ok(Health::Good(self.exit_country(&good).await))
    }

    fn trace_urls(&self) -> Vec<String> {
        self.trace.clone()
    }
}
