//! Выдуманные данные для снимков и проверки в браузере. Адреса из диапазонов для документации, настоящих здесь нет.

use airoute_contract::{CheckItem, ConnLog, EventKind, Group, HostStat, LatencyPoint, LinkEvent, ProxyView, Stats, Status};

fn group(id: &str, name: &str, hint: &str, domains: &[&str]) -> Group {
    Group { id: id.into(), name: name.into(), hint: hint.into(), domains: domains.iter().map(|&d| d.into()).collect() }
}

pub fn groups() -> Vec<Group> {
    vec![
        group("claude", "Claude", "Claude для Windows и claude.ai в браузере", &["claude.ai", "anthropic.com"]),
        group("openai", "ChatGPT и Codex", "ChatGPT, приложение Codex и chatgpt.com в браузере", &["chatgpt.com", "openai.com"]),
        group("antigravity", "Antigravity и Gemini", "редактор и агент Google", &["antigravity.google", "gemini.google.com"]),
        group("other", "Другие ИИ-сервисы", "Всё остальное из списка", &["poe.com"]),
    ]
}

pub fn presets() -> Vec<Group> {
    [
        ("cursor", "Grok Build", "редактор Cursor (теперь называется Grok Build)"),
        ("perplexity", "Perplexity", "perplexity.ai"),
        ("midjourney", "Midjourney", "midjourney.com"),
        ("grok", "Grok и xAI", "grok.com"),
        ("mistral", "Mistral", "chat.mistral.ai"),
        ("copilot", "GitHub Copilot", "githubcopilot.com"),
        ("elevenlabs", "ElevenLabs", "elevenlabs.io"),
        ("suno", "Suno", "suno.com"),
        ("spotify", "Spotify", "spotify.com"),
        ("notion", "Notion AI", "notion.so"),
    ]
    .map(|(id, name, hint)| group(id, name, hint, &[hint]))
    .into()
}

/// Прокси, как его показывает окно.
pub fn proxy(id: String, name: String, scheme: &str, display: String, active: bool) -> ProxyView {
    ProxyView { id, name, scheme: scheme.into(), display, active, incomplete: false }
}

pub fn proxies() -> Vec<ProxyView> {
    [("p1", "Мой", "vless", "nl.example.net:443"), ("p2", "Рабочий", "socks5", "fi.example.net:1080"), ("p3", "Запасной", "http", "203.0.113.80:8080")]
        .map(|(id, name, scheme, display)| proxy(id.into(), name.into(), scheme, display.into(), id == "p1"))
        .into()
}

pub fn long_proxies() -> Vec<ProxyView> {
    let mut list = proxies();
    list[0].name = "Амстердам, домашний сервер у брата (основной)".into();
    list[0].display = "very-long-subdomain.amsterdam-home.example.net:443".into();
    list
}

/// Для проверки на прочность: 60 адресов в одной группе и сколько угодно прокси.
pub fn many_domains(mut groups: Vec<Group>) -> Vec<Group> {
    for g in groups.iter_mut().filter(|g| g.id == "claude" || g.id == "other") {
        let more: Vec<String> = (1..=58).map(|i| format!("{}-long-subdomain-number-{i}.example-content-delivery.com", g.id)).collect();
        g.domains.extend(more);
    }
    groups
}

pub fn many_proxies(n: usize) -> Vec<ProxyView> {
    (0..n)
        .map(|i| {
            let number = i + 1;
            let name = if i == 3 {
                "Очень длинное название прокси, который купили для поездки и забыли переименовать".into()
            } else {
                format!("Сервер {number}")
            };
            proxy(format!("p{number}"), name, "socks5", format!("proxy-{number}.example.net:1080"), i == 0)
        })
        .collect()
}

pub fn events(now: i64) -> Vec<LinkEvent> {
    [
        (4, EventKind::Back, "Связь с прокси восстановлена"),
        (5, EventKind::Frozen, "Прокси не ответил, Claude и ChatGPT заморожены"),
        (151, EventKind::Network, "Сменилась сеть, страна проверена"),
    ]
    .map(|(minutes, kind, text)| LinkEvent { ts: now - minutes * 60_000, kind, text: text.into() })
    .into()
}

/// Задержка за 10 минут, всегда одна и та же, чтобы снимки можно было сравнивать.
pub fn latency(now: i64) -> Vec<LatencyPoint> {
    (0..120)
        .map(|i| {
            let x = f64::from(i);
            let spike = if i == 77 { 70.0 } else { 0.0 };
            // значения всегда положительные, поэтому .5 округляется вверх
            let ms = (84.0 + 11.0 * (x / 3.1).sin() + 7.0 * (x / 1.7).sin() + spike).round() as u64;
            (now - i64::from(119 - i) * 5000, Some(ms))
        })
        .collect()
}

pub fn stats(now: i64) -> Stats {
    // счётчики растут со временем у Claude и ChatGPT: по ним на схеме бегут капсулы
    let grown = |step: u64| (now / 1000 % 100_000) as u64 * step;
    let host = |host: &str, up, down, conns, errors| HostStat { host: host.into(), up, down, conns, errors };
    let conn = |ago, host: &str, up, down, ms| ConnLog { ts: now - ago, host: host.into(), via: "Нидерланды".into(), up, down, ms, error: None };
    Stats {
        active: 3,
        total_up: 13_000_000,
        total_down: 185_000_000,
        hosts: vec![
            host("claude.ai", 2_100_000 + grown(300), 33_000_000 + grown(900), 41, 0),
            host("api.anthropic.com", 1_400_000, 18_000_000, 22, 0),
            host("chatgpt.com", 700_000 + grown(200), 10_000_000 + grown(700), 17, 1),
        ],
        log: vec![conn(3000, "claude.ai", 3200, 48_000, 82), conn(9000, "chatgpt.com", 900, 12_000, 91)],
    }
}

/// `result` — параметр checks: "warn", "fail" или "unknown".
pub fn checks(result: Option<&str>) -> Vec<CheckItem> {
    let fail = result == Some("fail");
    let warn = result == Some("warn");
    let unknown = result == Some("unknown");
    let item = |id: &str, name: &str, status, text: &str, ms| CheckItem { id: id.into(), name: name.into(), status, text: text.into(), ms };
    vec![
        item(
            "conn",
            "Прокси отвечает",
            if fail { Status::Fail } else { Status::Ok },
            if fail { "Нет ответа за 10 секунд" } else { "Соединение есть" },
            (!fail).then_some(84),
        ),
        item("country", "Страна выхода", Status::Ok, "NL", None),
        item(
            "anthropic",
            "api.anthropic.com",
            match () {
                () if warn => Status::Warn,
                () if unknown => Status::Unknown,
                () => Status::Ok,
            },
            if warn { "Отвечает медленно" } else if unknown { "без браузера не проверить" } else { "Открывается" },
            Some(if warn { 940 } else { 130 }),
        ),
        item("claude", "claude.ai", Status::Unknown, "без браузера не проверить", Some(240)),
        item("openai", "api.openai.com", Status::Ok, "Открывается", Some(164)),
        item("google", "Google (Antigravity)", Status::Ok, "Открывается", Some(95)),
    ]
}

/// Что нового в обновлении, которое «находит» демо.
pub const NOTES: &str = "## Что нового
- Защита от утечки: без прокси сервисы ИИ не выходят в сеть напрямую
- Программы замирают при обрыве и продолжают с того же места
- Claude Code и Codex CLI ставятся прямо из AIRoute
- Новый вид: схема линий на главной и в мини-окне
- Свой промежуток проверки, от минуты до суток
- Адреса и трафик переехали в «Программы»
- Исправлены значки Grok Build и ChatGPT";
