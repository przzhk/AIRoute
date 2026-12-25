//! Разбор ответов источников. Без сети. Любой неожиданный вид ответа — «нет данных», а не «чисто».

use airoute_contract::{Finding, Gap, NetKind, Network};
use serde_json::Value;
use std::net::{IpAddr, Ipv4Addr};

/// Жалоба на форуме старше этого срока — давняя запись, не предупреждение.
const FRESH_MS: i64 = 90 * 24 * 3600 * 1000;
/// Чужие слова об отказе показываются человеку: не длиннее этого.
const REASON_LIMIT: usize = 160;

/// Код ответа, который сам по себе означает «нет данных».
fn status(code: u16) -> Result<(), Gap> {
    match code {
        200 => Ok(()),
        429 => Err(Gap::Limit),
        other => Err(Gap::Http(other)),
    }
}

fn json(body: &[u8]) -> Result<Value, Gap> {
    serde_json::from_slice(body).map_err(|_| Gap::Format)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(REASON_LIMIT).collect()
}

/// proxycheck.io v3. Отказ и лимит он объясняет в теле при любом коде ответа.
pub fn proxycheck(code: u16, body: &[u8]) -> Result<Finding, Gap> {
    let Ok(v) = json(body) else { return Err(status(code).err().unwrap_or(Gap::Format)) };
    match v["status"].as_str() {
        Some("ok" | "warning") => {}
        Some("denied" | "error") => {
            let message = text(&v["message"]);
            let limit = code == 429 || message.contains("exhausted");
            return Err(if limit { Gap::Limit } else { Gap::Refused(message) });
        }
        _ => return Err(status(code).err().unwrap_or(Gap::Format)),
    }
    // ответ лежит под ключом-адресом, и записан адрес может быть не так, как его спрашивали
    let found = v.as_object().and_then(|o| o.values().find(|x| x["network"].is_object())).ok_or(Gap::Format)?;
    let (network, marks) = (&found["network"], &found["detections"]);
    if !marks.is_object() {
        return Err(Gap::Format);
    }
    let mark = |name: &str| marks[name].as_bool().unwrap_or(false);
    let kind = match network["type"].as_str() {
        Some("Residential") => Some(NetKind::Residential),
        Some("Wireless") => Some(NetKind::Wireless),
        Some("Hosting") => Some(NetKind::Hosting),
        Some("Business") => Some(NetKind::Business),
        _ => None,
    };
    let attacks = found["attack_history"].as_object().into_iter().flatten();
    Ok(Finding::Network(Network {
        kind,
        provider: text(&network["provider"]),
        asn: text(&network["asn"]),
        country: text(&found["location"]["country_code"]),
        vpn: mark("vpn"),
        tor: mark("tor"),
        proxy: mark("proxy"),
        hosting: mark("hosting"),
        compromised: mark("compromised"),
        scraper: mark("scraper"),
        operator: text(&found["operator"]["name"]),
        attacks: attacks.filter_map(|(k, n)| Some((k.clone(), u32::try_from(n.as_u64()?).ok().filter(|n| *n > 0)?))).collect(),
        delisted: found["detection_history"]["delisted"].as_bool().unwrap_or(false),
    }))
}

/// StopForumSpam.
pub fn forum(code: u16, body: &[u8], now: i64) -> Result<Finding, Gap> {
    status(code)?;
    let v = json(body)?;
    if v["success"] != 1 {
        return Err(if v["error"].is_string() { Gap::Refused(text(&v["error"])) } else { Gap::Format });
    }
    let ip = &v["ip"];
    match ip["appears"].as_u64() {
        Some(0) => Ok(Finding::Clear),
        Some(1) => {
            let last = ip["lastseen"].as_str().and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok());
            let last = last.ok_or(Gap::Format)?.and_utc().timestamp_millis();
            let times = ip["frequency"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(Gap::Format)?;
            Ok(Finding::Forum { times, last, fresh: now - last < FRESH_MS, tor: ip["torexit"] == 1 })
        }
        _ => Err(Gap::Format),
    }
}

/// Ответ DNS-списка через dns.google: None — имени нет, Some — код записи из 127.0.0.0/8.
/// Коды 127.255.255.x списки присылают вместо отказа, а чужие адреса подставляют заглушки провайдеров.
pub fn dns(code: u16, body: &[u8]) -> Result<Option<u8>, Gap> {
    status(code)?;
    let v = json(body)?;
    match v["Status"].as_u64() {
        Some(3) => Ok(None),
        Some(0) => {
            let records = v["Answer"].as_array().into_iter().flatten().filter(|a| a["type"] == 1);
            let codes: Vec<_> = records.map(|a| a["data"].as_str().and_then(|d| d.parse::<Ipv4Addr>().ok()).map(|ip| ip.octets())).collect();
            let honest = |o: &Option<[u8; 4]>| matches!(o, Some([127, b, c, _]) if (*b, *c) != (255, 255));
            match codes.first() {
                Some(Some([.., last])) if codes.iter().all(honest) => Ok(Some(*last)),
                _ => Err(Gap::Format),
            }
        }
        _ => Err(Gap::Format),
    }
}

/// Имя адреса в DNS-списке: октеты (у IPv6 — полубайты) задом наперёд.
pub fn reverse_name(ip: IpAddr) -> String {
    let parts: Vec<String> = match ip {
        IpAddr::V4(ip) => ip.octets().iter().rev().map(u8::to_string).collect(),
        IpAddr::V6(ip) => ip.octets().iter().rev().flat_map(|b| [format!("{:x}", b & 15), format!("{:x}", b >> 4)]).collect(),
    };
    parts.join(".")
}

/// Сеть из списка DROP.
#[derive(Debug, PartialEq)]
pub struct Block {
    pub cidr: String,
    base: IpAddr,
    bits: u32,
}

impl Block {
    fn parse(cidr: &str) -> Option<Block> {
        let (base, bits) = cidr.split_once('/')?;
        let (base, bits) = (base.parse::<IpAddr>().ok()?, bits.parse::<u32>().ok()?);
        (bits <= if base.is_ipv4() { 32 } else { 128 }).then(|| Block { cidr: cidr.into(), base, bits })
    }

    pub fn holds(&self, ip: IpAddr) -> bool {
        // общая часть адресов: всё, кроме младших `width - bits` бит
        let same = |a: u128, b: u128, width: u32| (a ^ b).checked_shr(width - self.bits).unwrap_or(0) == 0;
        match (self.base, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => same(u32::from(a).into(), u32::from(b).into(), 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => same(a.into(), b.into(), 128),
            _ => false,
        }
    }
}

/// Файл DROP: по записи в строке, последняя строка — сведения о списке. Без неё или с другим числом записей файл
/// обрезан. Возвращает дату списка (мс) и сети.
pub fn drop_list(body: &[u8]) -> Result<(i64, Vec<Block>), Gap> {
    let mut blocks = Vec::new();
    let mut about = None;
    for line in body.split(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty()) {
        let v = json(line)?;
        if about.is_some() {
            return Err(Gap::Format);
        }
        if v["type"] == "metadata" {
            about = Some((v["timestamp"].as_i64().ok_or(Gap::Format)?, v["records"].as_u64().ok_or(Gap::Format)?));
        } else {
            blocks.push(v["cidr"].as_str().and_then(Block::parse).ok_or(Gap::Format)?);
        }
    }
    match about {
        Some((seconds, records)) if records == blocks.len() as u64 && records > 0 => Ok((seconds * 1000, blocks)),
        _ => Err(Gap::Format),
    }
}

/// Адрес из интернета: только такие есть смысл и можно называть чужим службам.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            let shared = a == 100 && (64..128).contains(&b);
            let benchmarking = a == 198 && (b == 18 || b == 19);
            !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_documentation() || ip.is_multicast() || a == 0 || a >= 240 || shared || benchmarking)
        }
        // только глобальные адреса, без диапазона для документации
        IpAddr::V6(ip) => ip.segments()[0] & 0xe000 == 0x2000 && ip.segments()[..2] != [0x2001, 0x0db8],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ответы ниже — настоящие (2026-12-25) о публичных адресах, сокращённые.
    const TOR: &str = r#"{"version":"24-June-2026","status":"ok","171.25.193.25":{
        "network":{"asn":"AS198093","range":"171.25.193.0/24","provider":"Foreningen for digitala fri- och rattigheter","type":"Business"},
        "location":{"country_code":"SE"},
        "detections":{"proxy":false,"vpn":false,"compromised":false,"scraper":false,"tor":true,"hosting":false,"risk":100,"confidence":100},
        "detection_history":{"delisted":false,"delist_datetime":"2026-12-25T02:02:00Z"},
        "attack_history":{"login_attempt":1,"registration_attempt":1},
        "operator":{"name":"TOR","url":"https://www.torproject.org/"}},"query_time":12}"#;
    const HOME: &str = r#"{"status":"ok","75.75.75.75":{
        "network":{"asn":"AS7922","provider":"Comcast Cable Communications, LLC","type":"Residential"},"location":{"country_code":"US"},
        "detections":{"proxy":false,"vpn":false,"compromised":false,"scraper":false,"tor":false,"hosting":false},
        "detection_history":null,"attack_history":null,"operator":null}}"#;

    fn network(body: &str) -> Network {
        match proxycheck(200, body.as_bytes()) {
            Ok(Finding::Network(n)) => n,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn proxycheck_answers() {
        let tor = network(TOR);
        assert_eq!((tor.kind, tor.asn.as_str(), tor.country.as_str(), tor.operator.as_str()), (Some(NetKind::Business), "AS198093", "SE", "TOR"));
        assert_eq!((tor.tor, tor.vpn, tor.hosting, tor.compromised, tor.delisted), (true, false, false, false, false));
        assert_eq!(tor.attacks, [("login_attempt".to_string(), 1), ("registration_attempt".to_string(), 1)]);
        let home = network(HOME);
        assert_eq!((home.kind, home.attacks.len(), home.operator.as_str()), (Some(NetKind::Residential), 0, ""));
        // IPv6, причём под ключом, записанным иначе, чем спрашивали
        let v6 = r#"{"status":"warning","2606:4700:4700:0:0:0:0:1111":{"network":{"type":"Hosting","provider":"Cloudflare, Inc."},"detections":{"hosting":true}}}"#;
        assert_eq!((network(v6).kind, network(v6).hosting), (Some(NetKind::Hosting), true));
    }

    #[test]
    fn proxycheck_refusals_and_limits() {
        let denied = |message: &str| format!(r#"{{"status":"denied","message":"{message}"}}"#);
        let exhausted = denied("100 queries exhausted, if you sign up for a free API key you will be able to make 1,000 free queries per day.");
        for code in [200, 401, 429] {
            assert_eq!(proxycheck(code, exhausted.as_bytes()), Err(Gap::Limit), "{code}");
        }
        let proxy = "Your access to the API has been blocked due to using a proxy server to perform your query.";
        assert_eq!(proxycheck(403, denied(proxy).as_bytes()), Err(Gap::Refused(proxy.into())));
        let private = br#"{"version":"24-June-2026","status":"error","message":"No valid IP Addresses supplied."}"#;
        assert_eq!(proxycheck(400, private), Err(Gap::Refused("No valid IP Addresses supplied.".into())));
        let long = denied(&"x".repeat(500));
        assert_eq!(proxycheck(200, long.as_bytes()), Err(Gap::Refused("x".repeat(REASON_LIMIT))));
        for (code, body, want) in [
            (503, "<html>", Gap::Http(503)),
            (429, "", Gap::Limit),
            (200, "<html>", Gap::Format),
            (200, "{}", Gap::Format),
            (200, r#"{"status":"ok","query_time":1}"#, Gap::Format),
            (200, r#"{"status":"ok","1.1.1.1":{"network":{}}}"#, Gap::Format),
        ] {
            assert_eq!(proxycheck(code, body.as_bytes()), Err(want), "{code} {body}");
        }
    }

    #[test]
    fn forum_answers_and_their_age() {
        let listed = br#"{"success":1,"ip":{"value":"171.25.193.25","appears":1,"frequency":26,"lastseen":"2026-12-19 20:51:51","torexit":1,"confidence":85.25}}"#;
        let last = 1_797_713_511_000; // 2026-12-19 20:51:51 UTC
        assert_eq!(forum(200, listed, last + FRESH_MS - 1), Ok(Finding::Forum { times: 26, last, fresh: true, tor: true }));
        assert_eq!(forum(200, listed, last + FRESH_MS), Ok(Finding::Forum { times: 26, last, fresh: false, tor: true }));
        let clean = br#"{"success":1,"ip":{"value":"1.1.1.1","frequency":0,"appears":0,"asn":13335,"country":"us"}}"#;
        assert_eq!(forum(200, clean, 0), Ok(Finding::Clear));
        assert_eq!(forum(200, br#"{"success":0,"error":"rate limit exceeded"}"#, 0), Err(Gap::Refused("rate limit exceeded".into())));
        assert_eq!(forum(429, b"", 0), Err(Gap::Limit));
        assert_eq!(forum(403, b"", 0), Err(Gap::Http(403)));
        for bad in [r#"{"success":1,"ip":{}}"#, r#"{"success":1,"ip":{"appears":1,"frequency":2}}"#, r#"{}"#, "ok"] {
            assert_eq!(forum(200, bad.as_bytes(), 0), Err(Gap::Format), "{bad}");
        }
    }

    #[test]
    fn dns_list_answers() {
        let listed = br#"{"Status":0,"Answer":[{"name":"25.193.25.171.dnsbl.dronebl.org.","type":1,"TTL":300,"data":"127.0.0.8"}]}"#;
        assert_eq!(dns(200, listed), Ok(Some(8)));
        let absent = br#"{"Status":3,"Authority":[{"name":"bl.spamcop.net.","type":6,"data":"bl.spamcop.net. h.example. 1 2 3 4 0"}]}"#;
        assert_eq!(dns(200, absent), Ok(None));
        let answer = |data: &str| format!(r#"{{"Status":0,"Answer":[{{"type":5,"data":"alias."}},{{"type":1,"data":"{data}"}}]}}"#);
        assert_eq!(dns(200, answer("127.0.0.2").as_bytes()), Ok(Some(2)));
        // отказ списка, заглушка провайдера, пустой ответ и сбой сервера — это не «не найден»
        for body in [answer("127.255.255.254"), answer("198.51.100.1"), answer("x"), r#"{"Status":0}"#.into(), r#"{"Status":2}"#.into()] {
            assert_eq!(dns(200, body.as_bytes()), Err(Gap::Format), "{body}");
        }
        assert_eq!(dns(505, b""), Err(Gap::Http(505)));
    }

    #[test]
    fn reversed_names() {
        assert_eq!(reverse_name("171.25.193.25".parse().unwrap()), "25.193.25.171");
        // тестовый адрес списков для IPv6
        assert_eq!(reverse_name("::ffff:127.0.0.2".parse().unwrap()), "2.0.0.0.0.0.f.7.f.f.f.f.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0");
        assert_eq!(reverse_name("2606:4700:4700::1111".parse().unwrap()), "1.1.1.1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.7.4.0.0.7.4.6.0.6.2");
    }

    #[test]
    fn drop_matches_by_prefix_at_both_borders() {
        let holds = |cidr: &str, ip: &str| Block::parse(cidr).unwrap().holds(ip.parse().unwrap());
        assert!(holds("1.10.16.0/20", "1.10.16.0") && holds("1.10.16.0/20", "1.10.31.255"));
        assert!(!holds("1.10.16.0/20", "1.10.15.255") && !holds("1.10.16.0/20", "1.10.32.0"));
        assert!(holds("192.0.2.7/32", "192.0.2.7") && !holds("192.0.2.7/32", "192.0.2.6"));
        assert!(holds("0.0.0.0/0", "203.0.113.5"));
        assert!(holds("2001:678:254::/48", "2001:678:254:ffff::1") && !holds("2001:678:254::/48", "2001:678:255::"));
        assert!(!holds("::/0", "1.1.1.1") && !holds("0.0.0.0/0", "::1"));
        for bad in ["1.2.3.4", "1.2.3.4/33", "x/8", "::/129"] {
            assert_eq!(Block::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_truncated_drop_file_is_discarded() {
        let entries = "{\"cidr\":\"1.10.16.0/20\",\"sblid\":\"SBL256894\"}\n{\"cidr\":\"1.19.0.0/16\",\"sblid\":\"SBL434604\"}\n";
        let tail = r#"{"type":"metadata","timestamp":1798160204,"records":2,"copyright":"(c) 2026 The Spamhaus Project SLU"}"#;
        let (date, blocks) = drop_list(format!("{entries}{tail}\n").as_bytes()).unwrap();
        assert_eq!((date, blocks.len()), (1_798_160_204_000, 2));
        let short = entries.lines().next().unwrap();
        for bad in [entries.to_string(), format!("{short}\n{tail}"), format!("{entries}{}", &tail[..30]), format!("{tail}\n{entries}"), tail.replace('2', "0")] {
            assert_eq!(drop_list(bad.as_bytes()), Err(Gap::Format), "{bad}");
        }
    }

    #[test]
    fn only_addresses_from_the_internet_are_asked_about() {
        for ip in ["1.1.1.1", "171.25.193.25", "2606:4700:4700::1111"] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["10.0.0.1", "192.168.1.1", "127.0.0.1", "169.254.1.1", "100.64.0.1", "192.0.2.1", "198.18.0.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "::1", "fe80::1", "fc00::1", "2001:db8::1", "::ffff:1.1.1.1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }
}
