//! Проверка прокси: связь, IP, страна, доступ к сервисам, задержка и скорость.

use crate::config::{relay_url, Config};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize)]
pub struct CheckItem {
    pub id: String,
    pub name: String,
    pub status: String, // ok, warn, fail
    pub text: String,
    pub ms: Option<u64>,
}

pub const BLOCKED: &[&str] = &["RU", "BY", "CN", "HK", "MO", "IR", "KP", "SY", "CU"];

fn item(id: &str, name: &str, status: &str, text: String, ms: Option<u64>) -> CheckItem {
    CheckItem { id: id.into(), name: name.into(), status: status.into(), text, ms }
}

/// HTTP-клиент, который ходит через наш релей (а значит через активный прокси с запасными).
pub fn client_via_relay(port: u16, timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(relay_url(port)).unwrap())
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
    if s.contains("407") || s.to_lowercase().contains("proxy authentication") {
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
    let mut out = vec![];
    if cfg.proxies.is_empty() {
        return vec![item("proxy", "Прокси", "fail", "Сначала добавьте прокси.".into(), None)];
    }
    let t = Instant::now();
    let country = match ip_and_country(port).await {
        Err(e) => return vec![item("conn", "Связь с прокси", "fail", e, None)],
        Ok((ip, c)) => {
            out.push(item("conn", "Связь с прокси", "ok", format!("Внешний IP: {ip}"), Some(t.elapsed().as_millis() as u64)));
            if c.is_empty() {
                out.push(item("country", "Страна IP", "warn", "Не удалось узнать страну".into(), None));
            } else if BLOCKED.contains(&c.as_str()) {
                out.push(item("country", "Страна IP", "fail", format!("{c} — Claude, ChatGPT и Google там не работают. Нужен прокси из другой страны."), None));
            } else {
                out.push(item("country", "Страна IP", "ok", c.clone(), None));
            }
            c
        }
    };
    let cl = client_via_relay(port, Duration::from_secs(20));
    let probes: [(&str, &str, &str, &str, Option<&str>); 4] = [
        ("anthropic", "api.anthropic.com", "POST", "https://api.anthropic.com/v1/messages", Some("{}")),
        ("claude", "claude.ai", "GET", "https://claude.ai/", None),
        ("openai", "api.openai.com", "GET", "https://api.openai.com/v1/models", None),
        ("google", "Google (Antigravity)", "POST", "https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist", Some("{}")),
    ];
    for (id, name, method, url, body) in probes {
        let t = Instant::now();
        let mut rb = if method == "POST" { cl.post(url) } else { cl.get(url) };
        if let Some(b) = body {
            rb = rb.header("content-type", "application/json").body(b);
        }
        match rb.send().await {
            Err(e) => out.push(item(id, name, "fail", format!("Через прокси до {name} не достучаться: {}", explain(&e)), None)),
            Ok(r) => {
                let ms = t.elapsed().as_millis() as u64;
                let code = r.status().as_u16();
                let loc = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let text = r.text().await.unwrap_or_default().to_lowercase();
                let blocked = match id {
                    "claude" => loc.contains("unavailable-in-region"),
                    "openai" => code == 403 && (text.contains("unsupported_country") || text.contains("not supported")),
                    "anthropic" => code == 403 && text.contains("region"),
                    _ => text.contains("location is not supported") || text.contains("not available in your country"),
                };
                if blocked {
                    out.push(item(id, name, "fail", format!("{name} не обслуживает страну этого IP {country}"), Some(ms)));
                } else {
                    out.push(item(id, name, "ok", format!("отвечает (код {code})"), Some(ms)));
                }
            }
        }
    }
    out
}
