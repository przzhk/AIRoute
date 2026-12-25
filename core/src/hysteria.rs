//! Ссылки hysteria2:// и hy2://: https://v2.hysteria.network/docs/developers/URI-Scheme/

use crate::proxy::{percent_decode, SingboxLink};
use crate::vless::server_host;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::collections::HashMap;

pub(crate) fn parse(link: &str) -> Result<SingboxLink, String> {
    let u = url::Url::parse(link).map_err(|e| match e {
        url::ParseError::InvalidPort => "порт в ссылке hysteria2 должен быть одним числом от 1 до 65535: перебор портов не поддерживается".to_string(),
        e => format!("не разобрал ссылку hysteria2: {e}"),
    })?;
    // имена без учёта регистра: пропущенный из-за одной буквы pinSHA256 остался бы непроверенным
    let query: HashMap<String, String> = u.query_pairs().map(|(k, v)| (k.to_ascii_lowercase(), v.into_owned())).collect();
    let p = |k: &str| query.get(k).map(String::as_str).filter(|v| !v.is_empty());
    if p("mport").is_some() {
        return Err("перебор портов (mport) не поддерживается: нужна ссылка с одним портом".into());
    }
    if p("ech").is_some() {
        return Err("шифрование ECH из ссылки hysteria2 не поддерживается".into());
    }

    let mut auth = percent_decode(u.username());
    // вход по имени и паролю: сервер ждёт их одной строкой «имя:пароль»
    if let Some(pass) = u.password() {
        auth = format!("{auth}:{}", percent_decode(pass));
    }
    if auth.is_empty() {
        return Err("в ссылке hysteria2 нет пароля".into());
    }
    let host = server_host(&u, "hysteria2")?;
    let port = u.port().unwrap_or(443);
    if port == 0 {
        return Err("в ссылке hysteria2 порт 0: нужен от 1 до 65535".into());
    }

    let mut tls = json!({"enabled": true, "server_name": p("sni").or(p("peer")).unwrap_or(&host)});
    if matches!(p("insecure").or(p("allowinsecure")), Some("1" | "true")) {
        tls["insecure"] = json!(true);
    }
    if let Some(pin) = p("pinsha256") {
        tls["certificate_public_key_sha256"] = json!([public_key_pin(pin)?]);
    }
    let mut outbound = json!({"type": "hysteria2", "tag": "proxy", "server": host, "server_port": port, "password": auth, "tls": tls});
    match p("obfs") {
        None | Some("none") => {}
        Some("salamander") => {
            let key = p("obfs-password").ok_or("в ссылке hysteria2 есть маскировка salamander, но нет obfs-password")?;
            outbound["obfs"] = json!({"type": "salamander", "password": key});
        }
        Some(other) => return Err(format!("маскировка «{other}» из ссылки hysteria2 не поддерживается, только salamander")),
    }

    let name = u.fragment().map(percent_decode).unwrap_or_default();
    Ok(SingboxLink { scheme: "hysteria2", host, port, user: auth, name, outbound })
}

/// sing-box сверяет только SHA-256 открытого ключа (base64). Отпечаток всего сертификата (hex) он проверить
/// не может, а молча пропустить проверку нельзя.
fn public_key_pin(pin: &str) -> Result<String, String> {
    // «+» из base64 разбор запроса превращает в пробел
    let pin = pin.replace(' ', "+");
    let hex: String = pin.chars().filter(|c| !matches!(c, ':' | '-')).collect();
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("pinSHA256 в ссылке — отпечаток всего сертификата, а проверить можно только отпечаток открытого ключа: \
                    нужна ссылка, где pinSHA256 записан в base64"
            .into());
    }
    match STANDARD.decode(&pin) {
        Ok(hash) if hash.len() == 32 => Ok(pin),
        _ => Err("pinSHA256 в ссылке hysteria2 должен быть SHA-256 открытого ключа в base64".into()),
    }
}

#[cfg(test)]
mod tests {
    use crate::proxy::parse_proxy;

    /// base64 от 32 байт, в котором есть и «+», и «/»
    const PIN: &str = "+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/v7+/s=";

    fn outbound(link: &str) -> serde_json::Value {
        crate::proxy::parse_link(link).unwrap().unwrap().outbound
    }

    #[test]
    fn full_link() {
        let link = "hysteria2://p%40ss+word@vpn.example.com:8443/?obfs=salamander&obfs-password=o%26k&sni=real.example.com\
                    &insecure=1&pinSHA256=%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fv7%2B%2Fs%3D#%D0%9C%D0%BE%D0%B9";
        let p = parse_proxy(link).unwrap();
        assert_eq!((p.scheme.as_str(), p.user.as_str(), p.pass.as_str()), ("hysteria2", "p@ss+word", link));
        assert_eq!(p.display(), "hysteria2://vpn.example.com:8443");
        assert_eq!(crate::proxy::parse_link(link).unwrap().unwrap().name, "Мой");
        let o = outbound(link);
        assert_eq!((o["type"].as_str(), o["server"].as_str(), o["server_port"].as_u64()), (Some("hysteria2"), Some("vpn.example.com"), Some(8443)));
        assert_eq!((o["password"].as_str(), o["obfs"]["type"].as_str(), o["obfs"]["password"].as_str()), (Some("p@ss+word"), Some("salamander"), Some("o&k")));
        assert_eq!(o["tls"]["server_name"], "real.example.com");
        assert_eq!(o["tls"]["insecure"], true);
        assert_eq!(o["tls"]["certificate_public_key_sha256"][0], PIN);
    }

    #[test]
    fn short_link_and_variants() {
        let o = outbound("HY2://secret@[2001:db8::1]");
        assert_eq!((o["server"].as_str(), o["server_port"].as_u64(), o["tls"]["server_name"].as_str()), (Some("2001:db8::1"), Some(443), Some("2001:db8::1")));
        assert!(o.get("obfs").is_none() && o["tls"].get("insecure").is_none() && o["tls"].get("certificate_public_key_sha256").is_none());
        assert_eq!(outbound("hy2://user:p%3Aw@h.example.com:1/?obfs=none")["password"], "user:p:w");
        // «+» не закодирован, имя параметра в другом регистре — отпечаток всё равно проверяется
        assert_eq!(outbound(&format!("hy2://s@h.example.com?PinSha256={PIN}"))["tls"]["certificate_public_key_sha256"][0], PIN);
    }

    /// Было: имя не латиницей оставалось в виде %D0%BF…, и сервер не находился.
    #[test]
    fn a_server_name_not_in_latin_becomes_punycode() {
        let o = outbound("hy2://s@пример.рф:443");
        assert_eq!((o["server"].as_str(), o["tls"]["server_name"].as_str()), (Some("xn--e1afmkfd.xn--p1ai"), Some("xn--e1afmkfd.xn--p1ai")));
    }

    #[test]
    fn refused() {
        for (link, word) in [
            ("hysteria2://h.example.com:443", "нет пароля"),
            ("hysteria2://a@h.example.com:443,5000-6000/", "перебор портов"),
            ("hysteria2://a@h.example.com:5000-6000", "перебор портов"),
            ("hysteria2://a@h.example.com:443?mport=5000-6000", "mport"),
            ("hysteria2://a@h.example.com:443?obfs=gecko&obfs-password=x", "«gecko»"),
            ("hysteria2://a@h.example.com:443?obfs=salamander", "нет obfs-password"),
            ("hysteria2://a@h.example.com:443?ech=AAAA", "ECH"),
            ("hysteria2://a@h.example.com:443?pinSHA256=BA:88:45:17:A1:ba:88:45:17:A1:ba:88:45:17:A1:ba:88:45:17:A1:ba:88:45:17:A1:ba:88:45:17:A1:ba:88", "всего сертификата"),
            ("hysteria2://a@h.example.com:443?pinSHA256=deadbeef", "в base64"),
            ("hysteria2://a@[zz]:443", "не разобрал"),
            ("hysteria2://a@h.example.com:0", "порт 0"),
        ] {
            let e = parse_proxy(link).map(|p| p.display()).unwrap_err();
            assert!(e.contains(word), "{link}: {e}");
        }
    }

    #[test]
    fn secrets_stay_out() {
        let p = parse_proxy("hy2://secret@h.example.com:443").unwrap();
        assert!(p.via_singbox() && !p.incomplete());
        let bare = p.without_secrets();
        assert!(bare.user.is_empty() && bare.pass.is_empty() && bare.incomplete());
        assert_eq!(bare.display(), "hysteria2://h.example.com:443");
    }
}
