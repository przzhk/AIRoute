//! Кто из станций передал данные между двумя отсчётами трафика. Счётчики в stats накопительные.

use super::list_traffic::covers;
use airoute_contract::HostStat;
use std::collections::HashMap;

/// Номера станций, через которые прошли байты; станция задана своими адресами. Первый отсчёт (prev = None)
/// ничего не даёт: неизвестно, когда они прошли. Уменьшившийся счётчик значит сброс, а не трафик.
pub fn active<'a>(prev: Option<&[HostStat]>, next: &[HostStat], stations: impl IntoIterator<Item = &'a [String]>) -> Vec<usize> {
    let Some(prev) = prev else { return vec![] };
    let before: HashMap<&str, u64> = prev.iter().map(|h| (h.host.as_str(), h.up + h.down)).collect();
    let grown = next.iter().filter(|h| h.up + h.down > before.get(h.host.as_str()).copied().unwrap_or(0));
    let moved: Vec<&str> = grown.map(|h| h.host.as_str()).collect();
    let touched = |domains: &[String]| moved.iter().any(|host| domains.iter().any(|d| covers(d, host)));
    stations.into_iter().enumerate().filter(|(_, domains)| touched(domains)).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capsules_only_where_the_counters_grew() {
        let host = |name: &str, up| HostStat { host: name.into(), up, conns: 1, ..HostStat::default() };
        let list = [vec!["claude.ai".to_string()], vec!["chatgpt.com".to_string()]];
        let run = |prev: Option<&[HostStat]>, next: &[HostStat]| active(prev, next, list.iter().map(Vec::as_slice));
        assert!(run(None, &[host("claude.ai", 5)]).is_empty());
        let before = [host("claude.ai", 5), host("chatgpt.com", 5)];
        assert_eq!(run(Some(&before), &[host("claude.ai", 9), host("chatgpt.com", 5)]), [0]);
        assert_eq!(run(Some(&[]), &[host("api.chatgpt.com", 1), host("notchatgpt.com", 1)]), [1]);
        assert!(run(Some(&[host("claude.ai", 50)]), &[host("claude.ai", 0)]).is_empty());
    }
}
