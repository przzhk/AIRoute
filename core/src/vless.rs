//! Ссылки vless:// и исходящее соединение sing-box для них.

use crate::proxy::{percent_decode, SingboxLink};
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

/// Отпечатки, которые знает sing-box 1.14.10 (common/tls/utls_client.go).
const FINGERPRINTS: [&str; 15] = [
    "chrome", "firefox", "edge", "safari", "360", "qq", "ios", "android", "random", "randomized",
    "chrome_psk", "chrome_psk_shuffle", "chrome_padding_psk_shuffle", "chrome_pq", "chrome_pq_psk",
];

/// Адрес сервера из ссылки. Имя не латиницей url оставляет в виде %XX (схема ему незнакома), а такое sing-box
/// не найдёт: переводим в punycode.
pub(crate) fn server_host(u: &url::Url, scheme: &str) -> Result<String, String> {
    let host = u.host_str().ok_or_else(|| format!("в ссылке {scheme} нет адреса сервера"))?;
    if !host.contains('%') {
        return Ok(host.trim_matches(['[', ']']).to_string());
    }
    url::Host::parse(host).map(|h| h.to_string()).map_err(|_| format!("не разобрал адрес сервера в ссылке {scheme}"))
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
    let host = server_host(&u, "vless")?;
    let port = u.port().ok_or("в ссылке vless нет порта")?;
    if port == 0 {
        return Err("в ссылке vless порт 0: нужен от 1 до 65535".into());
    }
    let params: HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    // иначе sing-box молча пошёл бы простым TCP и прокси «не работал» бы без причины
    if let Some(t) = params.get("type").filter(|t| !matches!(t.as_str(), "" | "tcp" | "raw" | "ws" | "grpc" | "httpupgrade" | "http" | "h2")) {
        return Err(format!("транспорт «{t}» из ссылки vless не поддерживается: нужна ссылка с tcp, ws, grpc, httpupgrade или http"));
    }
    let name = u.fragment().map(percent_decode).unwrap_or_default();
    let vless = Vless { uuid, host, port, name, params };
    vless.check()?;
    Ok(vless)
}

impl Vless {
    fn p(&self, k: &str) -> Option<&str> {
        self.params.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty())
    }

    /// Отказ при добавлении с названной причиной: иначе sing-box не запустится или прокси молча не заработает.
    fn check(&self) -> Result<(), String> {
        let no = |what: String| Err(format!("{what} из ссылки vless не поддерживается"));
        // другие значения sing-box не нужны, а ссылка с ними работает
        if let Some(e) = self.p("encryption").filter(|e| e.starts_with("mlkem")) {
            return no(format!("шифрование «{e}» (encryption)"));
        }
        if self.p("headerType") == Some("http") {
            return no("маскировка под HTTP (headerType=http)".into());
        }
        // udp443 — вариант Xray для того же потока
        if let Some(f) = self.p("flow").filter(|f| !matches!(*f, "xtls-rprx-vision" | "xtls-rprx-vision-udp443")) {
            return no(format!("поток «{f}» (flow)"));
        }
        let security = self.p("security").unwrap_or("none");
        match security {
            "none" => return Ok(()),
            "tls" | "reality" => {}
            other => return no(format!("защита «{other}» (security)")),
        }
        if let Some(fp) = self.p("fp").filter(|fp| !FINGERPRINTS.contains(fp)) {
            return no(format!("отпечаток «{fp}» (fp)"));
        }
        if security == "reality" {
            let key = self.p("pbk").unwrap_or("");
            if key.len() != 43 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                return Err("в ссылке vless нет открытого ключа Reality (pbk) или он повреждён: скопируйте ссылку целиком".into());
            }
            let sid = self.p("sid").unwrap_or("");
            if sid.len() > 16 || !sid.len().is_multiple_of(2) || !sid.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("sid в ссылке vless повреждён: это чётное число знаков 0–9 и a–f, не больше 16".into());
            }
        }
        Ok(())
    }

    /// Исходящее соединение sing-box.
    pub fn outbound(&self) -> Value {
        let mut o = json!({"type": "vless", "tag": "proxy", "server": self.host, "server_port": self.port, "uuid": self.uuid});
        if self.p("flow").is_some() {
            o["flow"] = json!("xtls-rprx-vision");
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
            "http" | "h2" => {
                let mut t = json!({"type": "http", "path": self.p("path").unwrap_or("/")});
                if let Some(h) = self.p("host") {
                    t["host"] = json!(h.split(',').collect::<Vec<_>>());
                }
                o["transport"] = t;
            }
            _ => {}
        }
        o
    }

    pub(crate) fn into_link(self) -> SingboxLink {
        let outbound = self.outbound();
        SingboxLink { scheme: "vless", host: self.host, port: self.port, user: self.uuid, name: self.name, outbound }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reality() {
        let v = parse_vless("vless://bf000d23-0752-40b4-affe-68f7707a9661@vpn.example.com:443?type=tcp&security=reality&pbk=jNXHt1yRo0vDuchQlIP6Z0ZvjT3KtzVI-T4E7RoLJS0&sid=ab12&sni=www.microsoft.com&fp=chrome&flow=xtls-rprx-vision#%D0%9C%D0%BE%D0%B9").unwrap();
        assert_eq!(v.name, "Мой");
        let o = v.outbound();
        assert_eq!(o["tls"]["reality"]["public_key"], "jNXHt1yRo0vDuchQlIP6Z0ZvjT3KtzVI-T4E7RoLJS0");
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
    /// Было: всё это принималось («прокси добавлен»), а потом молча не работало.
    #[test]
    fn a_link_that_cannot_work_is_refused_when_added() {
        let link = |port: u16, query: &str| format!("vless://bf000d23-0752-40b4-affe-68f7707a9661@h.example.com:{port}?{query}");
        let key = "A".repeat(43);
        for (query, word) in [
            ("flow=xtls-rprx-direct", "«xtls-rprx-direct»"),
            ("flow=none", "«none»"),
            ("security=tls&fp=randomizedalpn", "«randomizedalpn»"),
            ("security=xtls", "«xtls»"),
            ("security=TLS", "«TLS»"),
            ("encryption=mlkem768x25519plus.native.0rtt.x", "encryption"),
            ("headerType=http", "headerType=http"),
            ("security=reality", "pbk"),
            ("security=reality&pbk=KEY", "pbk"),
            (&format!("security=reality&pbk={key}="), "pbk"),
            (&format!("security=reality&pbk={key}&sid=abc"), "sid"),
            (&format!("security=reality&pbk={key}&sid=xy"), "sid"),
            // от такого sing-box 1.14.10 падает с panic
            (&format!("security=reality&pbk={key}&sid=0123456789abcdef01"), "sid"),
        ] {
            let e = parse_vless(&link(443, query)).unwrap_err();
            assert!(e.contains(word), "{query}: {e}");
        }
        assert!(parse_vless(&link(0, "")).unwrap_err().contains("порт 0"));
        // fp и pbk смотрятся, только когда они нужны
        for query in ["encryption=auto", "encryption=none&headerType=none&security=none&fp=zzz", "security=tls&pbk=KEY&sid=x"] {
            parse_vless(&link(443, query)).unwrap();
        }
    }
    #[test]
    fn values_reach_sing_box() {
        let outbound = |link: &str| parse_vless(link).unwrap().outbound();
        let id = "bf000d23-0752-40b4-affe-68f7707a9661";
        assert_eq!(outbound(&format!("vless://{id}@h.example.com:443?flow=xtls-rprx-vision-udp443"))["flow"], "xtls-rprx-vision");
        for t in ["http", "h2"] {
            let o = outbound(&format!("vless://{id}@h.example.com:443?type={t}&host=a.example.com,b.example.com"));
            assert_eq!(o["transport"]["host"], json!(["a.example.com", "b.example.com"]));
        }
        let v = parse_vless(&format!("vless://{id}@пример.рф:443?security=tls")).unwrap();
        assert_eq!(v.host, "xn--e1afmkfd.xn--p1ai");
        assert_eq!(v.outbound()["server"], v.host.as_str());
        assert_eq!(v.outbound()["tls"]["server_name"], v.host.as_str());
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
