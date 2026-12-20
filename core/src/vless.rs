//! Ссылки vless:// и конфигурация sing-box для них.

use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Vless {
    pub uuid: String,
    pub host: String,
    pub port: u16,
    pub name: String,
    pub params: HashMap<String, String>,
}

fn pct(s: &str) -> String {
    url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default()
}

pub fn parse_vless(link: &str) -> Result<Vless, String> {
    let u = url::Url::parse(link.trim()).map_err(|e| format!("не разобрал ссылку vless: {e}"))?;
    if u.scheme() != "vless" {
        return Err("это не ссылка vless://".into());
    }
    let uuid = pct(u.username());
    if uuid.len() < 8 {
        return Err("в ссылке vless нет UUID".into());
    }
    let host = u.host_str().ok_or("в ссылке vless нет адреса сервера")?.trim_matches(|c| c == '[' || c == ']').to_string();
    let port = u.port().ok_or("в ссылке vless нет порта")?;
    let params = u.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let name = u.fragment().map(pct).unwrap_or_default();
    Ok(Vless { uuid, host, port, name, params })
}

impl Vless {
    fn p(&self, k: &str) -> Option<&str> {
        self.params.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }

    /// Исходящее соединение sing-box.
    pub fn outbound(&self) -> Value {
        let mut o = json!({"type": "vless", "tag": "proxy", "server": self.host, "server_port": self.port, "uuid": self.uuid});
        if let Some(f) = self.p("flow") {
            o["flow"] = json!(f);
        }
        let security = self.p("security").unwrap_or("none");
        if security == "tls" || security == "reality" {
            let mut tls = json!({"enabled": true});
            if let Some(sni) = self.p("sni").or(self.p("peer")).or(self.p("host")) {
                tls["server_name"] = json!(sni);
            } else {
                tls["server_name"] = json!(self.host);
            }
            if let Some(alpn) = self.p("alpn") {
                tls["alpn"] = json!(alpn.split(',').collect::<Vec<_>>());
            }
            if self.p("allowInsecure") == Some("1") || self.p("insecure") == Some("1") {
                tls["insecure"] = json!(true);
            }
            let fp = self.p("fp").unwrap_or("chrome");
            tls["utls"] = json!({"enabled": true, "fingerprint": fp});
            if security == "reality" {
                let mut r = json!({"enabled": true, "public_key": self.p("pbk").unwrap_or("")});
                if let Some(sid) = self.p("sid") {
                    r["short_id"] = json!(sid);
                }
                tls["reality"] = r;
            }
            o["tls"] = tls;
        }
        match self.p("type").unwrap_or("tcp") {
            "ws" => {
                let mut t = json!({"type": "ws", "path": self.p("path").unwrap_or("/")});
                if let Some(h) = self.p("host") {
                    t["headers"] = json!({"Host": h});
                }
                o["transport"] = t;
            }
            "grpc" => o["transport"] = json!({"type": "grpc", "service_name": self.p("serviceName").unwrap_or("")}),
            "httpupgrade" => {
                let mut t = json!({"type": "httpupgrade", "path": self.p("path").unwrap_or("/")});
                if let Some(h) = self.p("host") {
                    t["host"] = json!(h);
                }
                o["transport"] = t;
            }
            "http" | "h2" => o["transport"] = json!({"type": "http", "path": self.p("path").unwrap_or("/")}),
            _ => {}
        }
        o
    }

    /// Полная конфигурация sing-box: локальный вход SOCKS/HTTP на 127.0.0.1:port.
    pub fn singbox_config(&self, local_port: u16) -> Value {
        json!({
            "log": {"level": "warn", "timestamp": true},
            "inbounds": [{"type": "mixed", "tag": "in", "listen": "127.0.0.1", "listen_port": local_port}],
            "outbounds": [self.outbound(), {"type": "direct", "tag": "direct"}],
            "route": {"final": "proxy"}
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reality() {
        let v = parse_vless("vless://bf000d23-0752-40b4-affe-68f7707a9661@vpn.example.com:443?type=tcp&security=reality&pbk=KEY&sid=ab12&sni=www.microsoft.com&fp=chrome&flow=xtls-rprx-vision#%D0%9C%D0%BE%D0%B9").unwrap();
        assert_eq!(v.name, "Мой");
        let o = v.outbound();
        assert_eq!(o["tls"]["reality"]["public_key"], "KEY");
        assert_eq!(o["tls"]["server_name"], "www.microsoft.com");
        assert_eq!(o["flow"], "xtls-rprx-vision");
    }
    #[test]
    fn ws() {
        let v = parse_vless("vless://bf000d23-0752-40b4-affe-68f7707a9661@1.2.3.4:8443?type=ws&security=tls&path=%2Fws&host=cdn.example.com").unwrap();
        let o = v.outbound();
        assert_eq!(o["transport"]["path"], "/ws");
        assert_eq!(o["tls"]["server_name"], "cdn.example.com");
    }
}
