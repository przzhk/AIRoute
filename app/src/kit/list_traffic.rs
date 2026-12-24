//! Чей это сайт и сколько через него прошло. Без DOM: проверяется тестами.

use airoute_contract::HostStat;
use std::collections::HashMap;

/// Список адресов под своим ключом: программа, набор или свои адреса.
#[derive(Clone, Debug, PartialEq)]
pub struct AddressList {
    pub key: String,
    pub domains: Vec<String>,
}

/// Адрес из списка покрывает себя и все поддомены.
pub fn covers(domain: &str, host: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
}

/// Свой список адресов, как он сохранён в программе: через пробелы, запятые или по строкам.
pub fn split_addresses(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';').filter(|part| !part.is_empty()).map(String::from).collect()
}

/// Список, к которому относится сайт: побеждает самый точный (длинный) адрес, при равенстве — тот, что раньше.
pub fn owner_of<'a>(host: &str, lists: &'a [AddressList]) -> Option<&'a str> {
    let lower = host.to_lowercase();
    let name = lower.strip_suffix('.').unwrap_or(&lower);
    let mut best = None;
    let mut length = 0;
    for list in lists {
        for domain in &list.domains {
            if domain.len() > length && covers(domain, name) {
                best = Some(list.key.as_str());
                length = domain.len();
            }
        }
    }
    best
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traffic {
    pub bytes: u64,
    pub hosts: Vec<HostStat>,
}

impl Traffic {
    fn add(&mut self, host: &HostStat) {
        self.bytes += host.up + host.down;
        self.hosts.push(host.clone());
    }
}

/// Раскладывает сайты по спискам. Второе значение — то, что не попало ни в один (например, через переменные окружения).
pub fn split_traffic(hosts: &[HostStat], lists: &[AddressList]) -> (HashMap<String, Traffic>, Traffic) {
    let mut by: HashMap<String, Traffic> = HashMap::new();
    let mut rest = Traffic::default();
    for host in hosts {
        match owner_of(&host.host, lists) {
            Some(key) => by.entry(key.into()).or_default().add(host),
            None => rest.add(host),
        }
    }
    (by, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Vec<AddressList> {
        [("claude", vec!["claude.ai", "anthropic.com"]), ("google", vec!["google.com"]), ("gemini", vec!["gemini.google.com"]), ("own", vec!["example.org"])]
            .into_iter()
            .map(|(key, domains)| AddressList { key: key.into(), domains: domains.into_iter().map(String::from).collect() })
            .collect()
    }

    fn host(name: &str, down: u64) -> HostStat {
        HostStat { host: name.into(), down, conns: 1, ..HostStat::default() }
    }

    #[test]
    fn a_site_belongs_to_the_most_exact_address_with_its_subdomains() {
        let lists = lists();
        assert_eq!(owner_of("claude.ai", &lists), Some("claude"));
        assert_eq!(owner_of("API.anthropic.com.", &lists), Some("claude"));
        assert_eq!(owner_of("x.gemini.google.com", &lists), Some("gemini"));
        assert_eq!(owner_of("mail.google.com", &lists), Some("google"));
        assert_eq!(owner_of("notclaude.ai", &lists), None);
    }

    #[test]
    fn traffic_is_split_between_lists_and_the_rest_is_kept() {
        let (by, rest) = split_traffic(&[host("claude.ai", 5), host("api.anthropic.com", 7), host("ollama.com", 3)], &lists());
        assert_eq!(by["claude"].bytes, 12);
        assert_eq!(by["claude"].hosts.len(), 2);
        assert_eq!(rest.bytes, 3);
        assert_eq!(by.get("google"), None);
    }

    #[test]
    fn own_addresses_are_read_from_the_saved_list() {
        assert_eq!(split_addresses("a.com\nb.org, c.net;d.io  "), ["a.com", "b.org", "c.net", "d.io"]);
        assert!(split_addresses("").is_empty());
    }
}
