//! Адреса самого релея (/proxy.pac, /health, /quit), ответы клиенту и запросы к релею на этом компьютере.
//! Формат /health и /quit не меняется: по нему старая копия программы и новая понимают друг друга.

use super::Relay;
use crate::config::Config;
use crate::route::build_pac;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

impl Relay {
    pub(super) async fn local(&self, mut client: TcpStream, req: &httparse::Request<'_, '_>) -> Result<(), String> {
        let path = req.path.unwrap_or("").split('?').next().unwrap_or("");
        let now = self.loaded();
        match path {
            "/proxy.pac" | "/wpad.dat" => {
                let headers = "Content-Type: application/x-ns-proxy-autoconfig\r\nCache-Control: no-store\r\n";
                reply(&mut client, "200 OK", headers, &build_pac(&now.rules, self.port)).await
            }
            "/health" => {
                let who = if self.pac_only { "guard" } else { "ok" };
                let body = format!("airoute {who} port={} proxy={}\n", self.port, !now.cfg.proxies.is_empty());
                respond(&mut client, 200, &body).await
            }
            "/quit" => self.quit(client, req, &now.cfg).await,
            _ => respond(&mut client, 404, "AIRoute relay").await,
        }
    }

    /// Просьба закрыться принимается только POST-запросом с токеном из настроек.
    async fn quit(&self, mut client: TcpStream, req: &httparse::Request<'_, '_>, cfg: &Config) -> Result<(), String> {
        let token = req.headers.iter().find(|h| h.name.eq_ignore_ascii_case("x-airoute-token")).map(|h| h.value);
        if req.method != Some("POST") || cfg.token.is_empty() || token != Some(cfg.token.as_bytes()) {
            return respond(&mut client, 403, "forbidden").await;
        }
        let Some(quit) = self.on_quit.clone() else {
            return respond(&mut client, 503, "shutdown unavailable").await;
        };
        respond(&mut client, 200, "bye").await?;
        tokio::task::spawn_blocking(move || quit());
        Ok(())
    }
}

/// Текстовый ответ; у 407 — с просьбой представиться.
pub(super) async fn respond(client: &mut TcpStream, code: u16, body: &str) -> Result<(), String> {
    let reason = match code {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        407 => "Proxy Authentication Required",
        _ => "Bad Gateway",
    };
    let auth = if code == 407 { "Proxy-Authenticate: Basic realm=\"upstream\"\r\n" } else { "" };
    let headers = format!("Content-Type: text/plain; charset=utf-8\r\n{auth}");
    reply(client, &format!("{code} {reason}"), &headers, body).await
}

async fn reply(client: &mut TcpStream, status: &str, headers: &str, body: &str) -> Result<(), String> {
    let s = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    client.write_all(s.as_bytes()).await.map_err(|e| e.to_string())
}

/// Отправляет запрос релею на этом компьютере и возвращает весь ответ.
fn local_request(port: u16, request: &str) -> Option<String> {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(800)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(1500)));
    s.write_all(request.as_bytes()).ok()?;
    let mut reply = String::new();
    let _ = s.read_to_string(&mut reply);
    Some(reply)
}

/// Просит работающую копию штатно закрыться. true — она приняла просьбу.
pub fn request_quit(port: u16, token: &str) -> bool {
    if port == 0 || token.is_empty() {
        return false;
    }
    let request = format!("POST /quit HTTP/1.1\r\nHost: 127.0.0.1\r\nX-AIRoute-Token: {token}\r\n\r\n");
    local_request(port, &request).is_some_and(|r| r.starts_with("HTTP/1.1 200") && r.contains("bye"))
}

fn health_says(port: u16, what: &str) -> bool {
    let request = "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    port != 0 && local_request(port, request).is_some_and(|r| r.contains(what))
}

/// Отвечает ли наш релей на порту.
pub fn relay_alive(port: u16) -> bool {
    health_says(port, "airoute ok")
}

/// Держит ли порт сторож, оставшийся после сбоя программы.
pub fn guard_serves(port: u16) -> bool {
    health_says(port, "airoute guard")
}
