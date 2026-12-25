//! Разбор строки прокси.

use crate::vless::Vless;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::IpAddr;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proxy {
    /// "http", "https", "socks5", "vless" или "hysteria2"
    pub scheme: String,
    pub host: String,
    pub port: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pass: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Http,
    Https,
    Socks5,
    Vless,
    Hysteria2,
}

/// Ссылка прокси, который работает через sing-box, разобранная для запуска.
pub struct SingboxLink {
    pub scheme: &'static str,
    pub host: String,
    pub port: u16,
    /// UUID или пароль из ссылки.
    pub user: String,
    pub name: String,
    /// Исходящее соединение sing-box.
    pub outbound: Value,
}

/// None — это не ссылка vless://, hysteria2:// или hy2://.
pub fn parse_link(raw: &str) -> Option<Result<SingboxLink, String>> {
    let raw = raw.trim();
    match raw.split_once("://")?.0.to_ascii_lowercase().as_str() {
        "vless" => Some(crate::vless::parse_vless(raw).map(Vless::into_link)),
        "hysteria2" | "hy2" => Some(crate::hysteria::parse(raw)),
        _ => None,
    }
}

impl Proxy {
    /// Вид прокси. Незнакомая схема из старого config.json работает как обычный HTTP.
    pub fn kind(&self) -> Kind {
        match self.scheme.as_str() {
            "https" => Kind::Https,
            "socks5" => Kind::Socks5,
            "vless" => Kind::Vless,
            "hysteria2" => Kind::Hysteria2,
            _ => Kind::Http,
        }
    }
    pub fn addr(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
    /// Прокси с адресом самого релея: соединения ходили бы по кругу, пока не кончатся порты компьютера.
    pub fn refuse_own_relay(&self, port: u16) -> Result<(), String> {
        let loops = |ip: IpAddr| ip.to_canonical().is_loopback() || ip.is_unspecified();
        // url разбирает и сокращённые записи вроде 127.1, которые понимает система
        let loopback = self.host.parse().map(loops).unwrap_or_else(|_| match url::Host::parse(&self.host) {
            Ok(url::Host::Ipv4(ip)) => loops(ip.into()),
            Ok(url::Host::Domain(name)) => name.trim_end_matches('.').rsplit('.').next() == Some("localhost"),
            _ => false,
        });
        if self.port == port && loopback {
            return Err("Это адрес самого AIRoute, а не прокси. Укажите адрес своего прокси.".into());
        }
        Ok(())
    }
    /// Работает через местный sing-box: в `pass` вся ссылка, а туннель открывается ещё до связи с сервером.
    pub fn via_singbox(&self) -> bool {
        matches!(self.kind(), Kind::Vless | Kind::Hysteria2)
    }
    /// Не хватает секрета (после импорта файла без паролей): нужно ввести заново.
    pub fn incomplete(&self) -> bool {
        if self.via_singbox() {
            self.pass.is_empty() || self.user.is_empty()
        } else {
            !self.user.is_empty() && self.pass.is_empty()
        }
    }
    /// Копия без секретов: без пароля, а у прокси по ссылке ещё и без самой ссылки и секрета из неё.
    pub fn without_secrets(&self) -> Proxy {
        let mut p = self.clone();
        p.pass.clear();
        if p.via_singbox() {
            p.user.clear();
        }
        p
    }
    /// Адрес без пароля, для показа.
    pub fn display(&self) -> String {
        if self.via_singbox() {
            return format!("{}://{}", self.scheme, self.addr());
        }
        let mut s = format!("{}://", self.scheme);
        if !self.user.is_empty() {
            s.push_str(&self.user);
            s.push_str(":•••@");
        }
        s + &self.addr()
    }
    pub fn basic_auth(&self) -> String {
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", self.user, self.pass))
        )
    }
}

pub fn looks_like_port(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) && s.len() <= 5 && matches!(s.parse::<u32>(), Ok(1..=65535))
}

pub fn looks_like_host(s: &str) -> bool {
    if s.is_empty() || s.contains([' ', '/', '\\', '@']) {
        return false;
    }
    if s.parse::<IpAddr>().is_ok() {
        return true;
    }
    if !s.contains('.') && s != "localhost" {
        return false;
    }
    s.chars().all(|c| c == '.' || c == '-' || c == '_' || c.is_ascii_alphanumeric() || !c.is_ascii())
}

fn split_host_port(s: &str) -> (&str, &str) {
    match s.rfind(':') {
        Some(i) => (s[..i].trim_matches(|c| c == '[' || c == ']'), &s[i + 1..]),
        None => (s, ""),
    }
}

/// %XX в логине, пароле и имени. «+» и «&» здесь обычные символы, а не разметка формы.
pub(crate) fn percent_decode(s: &str) -> String {
    let form = format!("x={}", s.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(form.as_bytes()).next().map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// Понимает: host:port, host:port:user:pass, user:pass:host:port,
/// user:pass@host:port, host:port@user:pass, http(s)://user:pass@host:port,
/// ссылки vless://, hysteria2:// и hy2://.
pub fn parse_proxy(raw: &str) -> Result<Proxy, String> {
    let mut s = raw.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`').trim();
    if s.is_empty() {
        return Err("пустая строка".into());
    }
    if let Some(link) = parse_link(s) {
        let l = link?;
        return Ok(Proxy { scheme: l.scheme.into(), host: l.host, port: l.port, user: l.user, pass: s.to_string() });
    }
    let mut scheme = "http".to_string();
    if let Some(i) = s.find("://") {
        let sc = s[..i].to_ascii_lowercase();
        s = &s[i + 3..];
        match sc.as_str() {
            "http" | "https" => scheme = sc,
            "socks" | "socks5" | "socks5h" => scheme = "socks5".into(),
            "socks4" | "socks4a" => return Err("SOCKS4 не поддерживается, нужен SOCKS5 или HTTP(S)".into()),
            _ => return Err(format!("непонятный тип прокси «{sc}»")),
        }
    }
    let s = s.trim_end_matches('/');
    let mut p = Proxy { scheme, host: String::new(), port: 0, user: String::new(), pass: String::new() };

    if let Some(at) = s.rfind('@') {
        let (left, right) = (&s[..at], &s[at + 1..]);
        let (lh, lp) = split_host_port(left);
        let (rh, rp) = split_host_port(right);
        let (host_part, user_part) = if looks_like_host(rh) && looks_like_port(rp) {
            (right, left)
        } else if looks_like_host(lh) && looks_like_port(lp) {
            (left, right)
        } else {
            return Err("не разобрал, где адрес, а где логин с паролем".into());
        };
        let (u, pw) = user_part.split_once(':').unwrap_or((user_part, ""));
        p.user = percent_decode(u);
        p.pass = percent_decode(pw);
        let (h, port) = split_host_port(host_part);
        return finish(p, h, port);
    }

    // IPv6 в скобках — одна часть: двоеточия внутри не разделители
    let parts: Vec<&str> = match s.strip_prefix('[').and_then(|r| r.split_once(']')) {
        Some((host, rest)) if rest.is_empty() || rest.starts_with(':') => std::iter::once(host).chain(rest.split(':').skip(1)).collect(),
        _ => s.split(':').collect(),
    };
    match parts.len() {
        1 => Err("в строке нет порта, нужен вид адрес:порт".into()),
        2 => finish(p, parts[0], parts[1]),
        3 => Err("три части — не хватает пароля или порта".into()),
        4 => {
            let a = looks_like_host(parts[0]) && looks_like_port(parts[1]);
            let b = looks_like_host(parts[2]) && looks_like_port(parts[3]);
            match (a, b) {
                (true, false) => {
                    p.user = parts[2].into();
                    p.pass = parts[3].into();
                    finish(p, parts[0], parts[1])
                }
                (false, true) => {
                    p.user = parts[0].into();
                    p.pass = parts[1].into();
                    finish(p, parts[2], parts[3])
                }
                _ => Err("из четырёх частей не понял, какая из них порт".into()),
            }
        }
        n => Err(format!("ожидал от двух до четырёх частей, а получил {n}")),
    }
}

fn finish(mut p: Proxy, host: &str, port: &str) -> Result<Proxy, String> {
    let (host, port) = (host.trim(), port.trim());
    if host.is_empty() {
        return Err("в строке нет адреса".into());
    }
    if !looks_like_host(host) {
        return Err(format!("«{host}» не похоже на адрес прокси"));
    }
    if !looks_like_port(port) {
        return Err(format!("«{port}» не похоже на порт (нужно число от 1 до 65535)"));
    }
    if p.user.is_empty() && !p.pass.is_empty() {
        return Err("есть пароль, но нет логина".into());
    }
    if !p.user.is_empty() && p.pass.is_empty() {
        return Err("есть логин, но нет пароля".into());
    }
    p.host = host.into();
    p.port = port.parse().unwrap();
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn good() {
        for (i, w) in [
            ("1.2.3.4:8000", "http://1.2.3.4:8000"),
            ("1.2.3.4:8000:user:pass", "http://user:•••@1.2.3.4:8000"),
            ("user:pass:1.2.3.4:8000", "http://user:•••@1.2.3.4:8000"),
            ("user:pass@proxy.example.com:3128", "http://user:•••@proxy.example.com:3128"),
            ("proxy.example.com:3128@user:pass", "http://user:•••@proxy.example.com:3128"),
            ("https://u:p@proxy.example.com:443/", "https://u:•••@proxy.example.com:443"),
            ("  'http://1.2.3.4:80'  ", "http://1.2.3.4:80"),
            ("socks5://u:p@1.2.3.4:1080", "socks5://u:•••@1.2.3.4:1080"),
            ("[2001:db8::1]:8080", "http://[2001:db8::1]:8080"),
            ("http://[2001:db8::1]:8080", "http://[2001:db8::1]:8080"),
            ("socks5://[::1]:1080", "socks5://[::1]:1080"),
            ("[2001:db8::1]:8080:user:pass", "http://user:•••@[2001:db8::1]:8080"),
        ] {
            assert_eq!(parse_proxy(i).map(|p| p.display()), Ok(w.to_string()), "{i}");
        }
        let p = parse_proxy("http://u%40x:p%3Aw@h.example.com:1").unwrap();
        assert_eq!((p.user.as_str(), p.pass.as_str()), ("u@x", "p:w"));
    }
    #[test]
    fn the_relay_address_is_refused_in_every_loopback_spelling() {
        let refused = |host: &str, port: u16| {
            let p = Proxy { scheme: "http".into(), host: host.into(), port, user: String::new(), pass: String::new() };
            p.refuse_own_relay(18800).is_err()
        };
        for host in ["127.0.0.1", "127.0.0.2", "127.1", "0.0.0.0", "localhost", "LocalHost.", "::1", "::", "::ffff:127.0.0.1", "0:0:0:0:0:0:0:1"] {
            assert!(refused(host, 18800), "{host}");
            assert!(!refused(host, 3128), "другой порт — другая программа на этом компьютере: {host}");
        }
        for host in ["1.2.3.4", "192.168.0.1", "2001:db8::1", "proxy.example.com", "localhost.example.com", "127.0.0.1.example.com"] {
            assert!(!refused(host, 18800), "{host}");
        }
    }
    #[test]
    fn bad() {
        for (i, w) in [
            ("", "пустая"),
            ("socks4://1.2.3.4:1080", "SOCKS4"),
            ("ftp://1.2.3.4:21", "непонятный"),
            ("1.2.3.4:8000:user", "три части"),
            ("1.2.3.4:99999", "порт"),
            ("1.2.3.4", "нет порта"),
            ("[2001:db8::1]", "нет порта"),
            ("a:b:c:d", "четырёх"),
            ("1.2.3.4:80:2.3.4.5:90", "четырёх"),
            ("1.2.3.4:8000:user:pa:ss", "ожидал"),
        ] {
            let e = parse_proxy(i).unwrap_err();
            assert!(e.contains(w), "{i}: {e}");
        }
    }
}
