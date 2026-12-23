//! Проверка прокси: связь, IP, страна, доступ к сервисам, задержка и скорость.

use crate::config::{relay_url, Config};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckItem {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub text: String,
    pub ms: Option<u64>,
    /// Само значение без подписи: IP у «conn», код страны у «country». В окно не уходит.
    #[serde(skip)]
    pub value: Option<String>,
}

pub const BLOCKED: &[&str] = &["RU", "BY", "CN", "HK", "MO", "IR", "KP", "SY", "CU"];

fn item(id: &str, name: &str, status: Status, text: String) -> CheckItem {
    CheckItem { id: id.into(), name: name.into(), status, text, ms: None, value: None }
}

/// Проверка доступа к одному сервису: куда обратиться и как по ответу понять отказ по стране.
struct Probe {
    id: &'static str,
    name: &'static str,
    url: &'static str,
    /// Есть тело — запрос POST, иначе GET.
    body: Option<&'static str>,
    /// Код ответа, заголовок location и текст ответа строчными буквами.
    blocked: fn(u16, &str, &str) -> bool,
}

const PROBES: [Probe; 4] = [
    Probe {
        id: "anthropic",
        name: "api.anthropic.com",
        url: "https://api.anthropic.com/v1/messages",
        body: Some("{}"),
        blocked: |code, _, text| code == 403 && text.contains("region"),
    },
    Probe {
        id: "claude",
        name: "claude.ai",
        url: "https://claude.ai/",
        body: None,
        blocked: |_, location, _| location.contains("unavailable-in-region"),
    },
    Probe {
        id: "openai",
        name: "api.openai.com",
        url: "https://api.openai.com/v1/models",
        body: None,
        blocked: |code, _, text| code == 403 && (text.contains("unsupported_country") || text.contains("not supported")),
    },
    Probe {
        id: "google",
        name: "Google (Antigravity)",
        url: "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist",
        body: Some("{}"),
        blocked: |_, _, text| text.contains("location is not supported") || text.contains("not available in your country"),
    },
];

/// HTTP-клиент, который ходит через наш релей (а значит через активный прокси с запасными).
pub fn client_via_relay(port: u16, timeout: Duration) -> reqwest::Client {
    let mut proxy = reqwest::Proxy::all(relay_url(port)).unwrap();
    // по токену релей узнаёт проверки самой программы и пропускает их, даже когда сервисы ИИ для всех закрыты
    let token = Config::load().map(|c| c.token).unwrap_or_default();
    if !token.is_empty() {
        proxy = proxy.basic_auth("airoute", &token);
    }
    reqwest::Client::builder()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mozilla/5.0 (AIRoute)")
        .timeout(timeout)
        .build()
        .unwrap()
}

fn explain(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    let mut src = std::error::Error::source(e);
    while let Some(x) = src {
        s = x.to_string();
        src = x.source();
    }
    // свой релей: hyper-util пишет «proxy authorization required»
    let lower = s.to_lowercase();
    if s.contains("407") || lower.contains("proxy authentication") || lower.contains("proxy authorization") {
        return "Прокси не принял логин или пароль".into();
    }
    if e.is_timeout() {
        return "Прокси не ответил вовремя".into();
    }
    s
}

pub async fn ip_and_country(port: u16) -> Result<(String, String), String> {
    let cl = client_via_relay(port, Duration::from_secs(20));
    let r = cl.get("https://api.ipify.org").send().await.map_err(|e| explain(&e))?;
    let code = r.status().as_u16();
    let body = r.text().await.unwrap_or_default();
    if code != 200 {
        let msg = body.trim();
        return Err(if msg.is_empty() { format!("Прокси отказал: код {code}") } else { msg.to_string() });
    }
    let ip = body.trim().to_string();
    let country = match cl.get("https://ipinfo.io/country").send().await {
        Ok(r) if r.status().is_success() => r.text().await.unwrap_or_default().trim().to_uppercase(),
        _ => String::new(),
    };
    Ok((ip, country))
}

/// Задержка: время на открытие туннеля до api.anthropic.com через активный прокси.
pub async fn latency(relay: &crate::relay::Relay) -> Result<u64, String> {
    let t = Instant::now();
    let (_s, _) = relay.tunnel("api.anthropic.com:443").await?;
    Ok(t.elapsed().as_millis() as u64)
}

/// Скорость скачивания через прокси, Мбит/с.
pub async fn speed(port: u16) -> Result<f64, String> {
    let cl = client_via_relay(port, Duration::from_secs(40));
    let t = Instant::now();
    let mut r = cl.get("https://speed.cloudflare.com/__down?bytes=25000000").send().await.map_err(|e| explain(&e))?;
    if !r.status().is_success() {
        return Err(format!("сервер скорости ответил {}", r.status()));
    }
    let mut total = 0u64;
    while let Ok(Some(chunk)) = r.chunk().await {
        total += chunk.len() as u64;
        if t.elapsed() > Duration::from_secs(12) {
            break;
        }
    }
    let secs = t.elapsed().as_secs_f64().max(0.001);
    Ok(total as f64 * 8.0 / secs / 1_000_000.0)
}

pub async fn run_checks(cfg: &Config) -> Vec<CheckItem> {
    let port = cfg.relay_port;
    if cfg.proxies.is_empty() {
        return vec![item("proxy", "Прокси", Status::Fail, "Сначала добавьте прокси.".into())];
    }
    let t = Instant::now();
    let (ip, country) = match ip_and_country(port).await {
        Ok(found) => found,
        Err(e) => return vec![item("conn", "Связь с прокси", Status::Fail, e)],
    };
    let conn = CheckItem {
        ms: Some(t.elapsed().as_millis() as u64),
        value: Some(ip.clone()),
        ..item("conn", "Связь с прокси", Status::Ok, format!("Внешний IP: {ip}"))
    };
    let mut out = vec![conn, country_item(&country)];
    out.extend(run_probes(&client_via_relay(port, Duration::from_secs(20)), &country).await);
    out
}

fn country_item(country: &str) -> CheckItem {
    let (status, text) = if country.is_empty() {
        (Status::Warn, "Не удалось узнать страну".into())
    } else if BLOCKED.contains(&country) {
        (Status::Fail, format!("{country} — Claude, ChatGPT и Google там не работают. Нужен прокси из другой страны."))
    } else {
        (Status::Ok, country.to_string())
    };
    let value = (!country.is_empty()).then(|| country.to_string());
    CheckItem { value, ..item("country", "Страна IP", status, text) }
}

/// Все сервисы проверяются одновременно: ждать приходится только самый медленный. Порядок — как в списке.
async fn run_probes(cl: &reqwest::Client, country: &str) -> [CheckItem; 4] {
    let [a, b, c, d] = &PROBES;
    let (a, b, c, d) = tokio::join!(run_probe(cl, a, country), run_probe(cl, b, country), run_probe(cl, c, country), run_probe(cl, d, country));
    [a, b, c, d]
}

async fn run_probe(cl: &reqwest::Client, probe: &Probe, country: &str) -> CheckItem {
    let t = Instant::now();
    let request = match probe.body {
        Some(body) => cl.post(probe.url).header("content-type", "application/json").body(body),
        None => cl.get(probe.url),
    };
    let response = match request.send().await {
        Ok(r) => r,
        Err(e) => {
            let text = format!("Через прокси до {} не достучаться: {}", probe.name, explain(&e));
            return item(probe.id, probe.name, Status::Fail, text);
        }
    };
    let ms = t.elapsed().as_millis() as u64;
    let code = response.status().as_u16();
    let location = response.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let body = response.text().await.unwrap_or_default().to_lowercase();
    CheckItem { ms: Some(ms), ..verdict(probe, country, code, &location, &body) }
}

/// Итог по ответу сервиса.
fn verdict(probe: &Probe, country: &str, code: u16, location: &str, body: &str) -> CheckItem {
    if (probe.blocked)(code, location, body) {
        let text = format!("{} не обслуживает страну этого IP {country}", probe.name);
        item(probe.id, probe.name, Status::Fail, text)
    } else {
        item(probe.id, probe.name, Status::Ok, format!("отвечает (код {code})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// «Релей», который на любой запрос отвечает этими байтами через `delay`.
    async fn fake_relay(reply: &'static str, delay: Duration) -> u16 {
        let ln = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = ln.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = ln.accept().await {
                tokio::spawn(async move {
                    let _ = s.read(&mut [0u8; 1024]).await;
                    tokio::time::sleep(delay).await;
                    let _ = s.write_all(reply.as_bytes()).await;
                });
            }
        });
        port
    }

    fn config(relay_port: u16) -> Config {
        let proxy = crate::proxy::parse_proxy("1.2.3.4:80").unwrap();
        Config { relay_port, proxies: vec![crate::config::ProxyEntry { id: "a".into(), name: "a".into(), proxy }], ..Config::default() }
    }

    #[tokio::test]
    async fn run_checks_without_proxies_returns_add_proxy_item() {
        let got = run_checks(&Config::default()).await;
        assert_eq!(
            serde_json::to_string(&got).unwrap(),
            r#"[{"id":"proxy","name":"Прокси","status":"fail","text":"Сначала добавьте прокси.","ms":null}]"#
        );
    }

    #[tokio::test]
    async fn run_checks_with_dead_relay_returns_only_the_conn_failure() {
        let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let got = run_checks(&config(dead)).await;
        assert_eq!(got.len(), 1);
        let v = serde_json::to_value(&got[0]).unwrap();
        assert_eq!((v["id"].as_str(), v["name"].as_str(), v["status"].as_str(), v["ms"].is_null()), (Some("conn"), Some("Связь с прокси"), Some("fail"), true));
    }

    /// C4: на 407 от своего релея hyper-util пишет «proxy authorization required» — это тоже про пароль.
    #[tokio::test]
    async fn explain_maps_proxy_auth_to_russian_text() {
        let port = fake_relay("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n", Duration::ZERO).await;
        let e = client_via_relay(port, Duration::from_secs(5)).get("https://example.test/").send().await.unwrap_err();
        assert_eq!(explain(&e), "Прокси не принял логин или пароль");
    }

    #[tokio::test]
    async fn probes_run_at_the_same_time_and_keep_their_order() {
        let port = fake_relay("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", Duration::from_millis(600)).await;
        let cl = client_via_relay(port, Duration::from_secs(20));
        let t = Instant::now();
        let got = run_probes(&cl, "DE").await;
        assert!(t.elapsed() < Duration::from_millis(1800), "по очереди вышло бы 2,4 с: {:?}", t.elapsed());
        assert_eq!(got.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["anthropic", "claude", "openai", "google"]);
        for i in &got {
            assert!(i.status == Status::Fail && i.ms.is_none(), "{i:?}");
            assert!(i.text.starts_with(&format!("Через прокси до {} не достучаться: ", i.name)), "{}", i.text);
        }
    }

    #[test]
    fn blocked_detection_per_service() {
        let [anthropic, claude, openai, google] = &PROBES;
        for (probe, code, location, body, blocked) in [
            (anthropic, 403, "", "request not allowed in this region", true),
            (anthropic, 401, "", "region", false),
            (claude, 307, "https://claude.ai/app-unavailable-in-region", "", true),
            (claude, 403, "", "unavailable-in-region", false),
            (openai, 403, "", "unsupported_country_region_territory", true),
            (openai, 403, "", "country not supported", true),
            (openai, 401, "", "not supported", false),
            (google, 200, "", "user location is not supported", true),
            (google, 403, "", "not available in your country", true),
            (google, 401, "", "unauthenticated", false),
        ] {
            let got = verdict(probe, "RU", code, location, body);
            let want = if blocked { format!("{} не обслуживает страну этого IP RU", probe.name) } else { format!("отвечает (код {code})") };
            assert_eq!((got.status == Status::Fail, got.text), (blocked, want), "{} {code} {body}", probe.id);
        }
    }

    #[test]
    fn country_item_texts_and_values() {
        for (country, status, text, value) in [
            ("", Status::Warn, "Не удалось узнать страну", None),
            ("DE", Status::Ok, "DE", Some("DE")),
            ("RU", Status::Fail, "RU — Claude, ChatGPT и Google там не работают. Нужен прокси из другой страны.", Some("RU")),
        ] {
            let i = country_item(country);
            assert_eq!(i.status, status, "{country}");
            assert_eq!((i.id.as_str(), i.name.as_str(), i.text.as_str(), i.value.as_deref()), ("country", "Страна IP", text, value));
        }
    }
}
