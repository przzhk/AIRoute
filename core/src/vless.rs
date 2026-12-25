//! Ссылки vless:// и конфигурация sing-box для них.

use crate::proxy::percent_decode;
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

pub fn parse_vless(link: &str) -> Result<Vless, String> {
    let u = url::Url::parse(link.trim()).map_err(|e| format!("не разобрал ссылку vless: {e}"))?;
    if u.scheme() != "vless" {
        return Err("это не ссылка vless://".into());
    }
    let uuid = percent_decode(u.username());
    if uuid.len() < 8 {
        return Err("в ссылке vless нет UUID".into());
    }
    let host = u.host_str().ok_or("в ссылке vless нет адреса сервера")?.trim_matches(|c| c == '[' || c == ']').to_string();
    let port = u.port().ok_or("в ссылке vless нет порта")?;
    let params: HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    // иначе sing-box молча пошёл бы простым TCP и прокси «не работал» бы без причины
    if let Some(t) = params.get("type").filter(|t| !matches!(t.as_str(), "" | "tcp" | "raw" | "ws" | "grpc" | "httpupgrade" | "http" | "h2")) {
        return Err(format!("транспорт «{t}» из ссылки vless не поддерживается: нужна ссылка с tcp, ws, grpc, httpupgrade или http"));
    }
    let name = u.fragment().map(percent_decode).unwrap_or_default();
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
            // отпечаток chrome провайдеры в России режут чаще, чем firefox
            let fp = self.p("fp").unwrap_or("firefox");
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
    #[test]
    fn default_fingerprint_is_firefox() {
        let link = "vless://bf000d23-0752-40b4-affe-68f7707a9661@h.example.com:443?security=tls";
        let fp = |link: &str| parse_vless(link).unwrap().outbound()["tls"]["utls"]["fingerprint"].clone();
        assert_eq!(fp(link), "firefox");
        assert_eq!(fp(&format!("{link}&fp=edge")), "edge");
    }
    #[test]
    fn unknown_transport_is_refused_by_name() {
        let link = |t: &str| format!("vless://bf000d23-0752-40b4-affe-68f7707a9661@h.example.com:443?type={t}");
        for t in ["xhttp", "splithttp", "kcp"] {
            let e = parse_vless(&link(t)).unwrap_err();
            assert!(e.contains(&format!("«{t}»")), "{e}");
        }
        for t in ["", "tcp", "raw"] {
            assert!(parse_vless(&link(t)).unwrap().outbound().get("transport").is_none(), "{t}");
        }
    }
}
