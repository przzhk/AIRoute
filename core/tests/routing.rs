//! Правила адресов: сами списки, порядок «что главнее», совпадение PAC с релеем и с описанием в docs.

use airoute_core::config::{normalize_domain, Config};
use airoute_core::hosts::{Group, GROUPS, PRESETS};
use airoute_core::route::{build_pac, host_of, Route, Rules};
use std::collections::{BTreeMap, BTreeSet, HashSet};

fn every_set() -> impl Iterator<Item = &'static Group> {
    GROUPS.iter().chain(PRESETS)
}

/// Все записи набора и то, как он с каждой поступает (слова — из docs/addresses.md).
fn entries(g: &'static Group) -> impl Iterator<Item = (&'static str, &'static str)> {
    let kind = |list: &'static [&'static str], what: &'static str| list.iter().map(move |d| (*d, what));
    kind(g.domains, "прокси").chain(kind(g.blocked, "блокировка")).chain(kind(g.blocked_in_relay, "блокировка в релее"))
}

/// Включены все группы и готовые наборы.
fn all_on() -> Config {
    Config { presets: PRESETS.iter().map(|g| (g.id.to_string(), true)).collect(), ..Config::default() }
}

fn with_own(own: &[&str]) -> Config {
    Config { extra_domains: own.iter().map(|d| d.to_string()).collect(), ..all_on() }
}

#[track_caller]
fn check(c: &Config, want: Option<Route>, hosts: &[&str]) {
    let rules = Rules::new(c);
    for host in hosts {
        assert_eq!(rules.of(host), want, "{host:?}");
    }
}

#[test]
fn lists_are_sane() {
    // под этими именами живут чужие друг другу службы: целиком их ни пускать, ни запрещать нельзя
    let shared = [
        "amazonaws.com", "s3.amazonaws.com", "awswaf.com", "azureedge.net", "blob.core.windows.net", "core.windows.net",
        "windows.net", "cloudflarestorage.com", "r2.cloudflarestorage.com", "cloudfront.net", "datadoghq.com", "github.com",
        "githubusercontent.com", "google.com", "clients6.google.com", "usercontent.google.com", "googleapis.com",
        "pa.googleapis.com", "googleusercontent.com", "gstatic.com", "run.app", "sentry.io", "ingest.sentry.io",
        "ingest.us.sentry.io", "usercontent.goog", "static.usercontent.goog",
    ];
    assert_eq!(every_set().map(|g| g.id).collect::<HashSet<_>>().len(), every_set().count(), "id наборов не повторяются");
    for g in every_set() {
        let mut seen = HashSet::new();
        for (host, _) in entries(g) {
            assert_eq!(normalize_domain(host).as_deref(), Some(host), "{}", g.id);
            assert!(seen.insert(host), "{}: {host} записан дважды", g.id);
            assert!(!shared.contains(&host), "{}: {host} — общая зона", g.id);
        }
    }
}

#[test]
fn an_entry_covers_subdomains_only_at_a_label_boundary() {
    let c = all_on();
    check(&c, Some(Route::Proxy), &["claude.ai", "CLAUDE.AI", "claude.ai.", "Api.Anthropic.COM.", "xa.claude.ai", "s-cdn.anthropic.com", ".claude.ai"]);
    check(&c, Some(Route::Block), &["a.claude.ai", "A.CLAUDE.AI.", "x.y.a.claude.ai", "browser-intake-datadoghq.com"]);
    check(&c, Some(Route::BlockInRelay), &["http-intake.logs.us5.datadoghq.com", "x.HTTP-intake.logs.us5.datadoghq.com."]);
    check(&c, None, &[
        "notclaude.ai", "claude.ai.evil.com", "claude.ai..", "ai", "datadoghq.com", "logs.us5.datadoghq.com", "google.com",
        "", ".", "localhost", "127.0.0.1", "1.2.3.4", "::1", "2001:db8::1",
    ]);
}

#[test]
fn host_is_cut_out_of_a_target() {
    for (target, host) in [("a.claude.ai:443", "a.claude.ai"), ("a.claude.ai", "a.claude.ai"), ("[::1]:443", "::1"), ("1.2.3.4:80", "1.2.3.4"), ("", "")] {
        assert_eq!(host_of(target), host, "{target}");
    }
}

#[test]
fn own_addresses_are_proxied_and_switch_off_blocks_at_and_below_them() {
    // равный запрещённому
    let c = with_own(&["https://A.Claude.ai./x"]);
    check(&c, Some(Route::Proxy), &["a.claude.ai", "x.a.claude.ai"]);
    check(&c, Some(Route::Block), &["a.claude.com"]);
    // выше запрещённого: снимает запреты под собой, но не соседние
    let c = with_own(&["anthropic.com", "datadoghq.com"]);
    check(&c, Some(Route::Proxy), &["a.anthropic.com", "a-api.anthropic.com", "datadoghq.com", "http-intake.logs.us5.datadoghq.com"]);
    check(&c, Some(Route::Block), &["a.claude.ai", "browser-intake-datadoghq.com"]);
    // ниже запрещённого: сам свой адрес и всё под ним, выше запрет остаётся
    let c = with_own(&["x.a.claude.ai"]);
    check(&c, Some(Route::Proxy), &["x.a.claude.ai", "y.x.a.claude.ai"]);
    check(&c, Some(Route::Block), &["a.claude.ai", "z.a.claude.ai"]);
    // нигде не записанный
    check(&with_own(&["example.com", "мусор"]), Some(Route::Proxy), &["example.com", "api.example.com"]);
}

#[test]
fn a_switched_off_set_takes_its_blocks_with_it() {
    let mut c = Config::default();
    check(&c, Some(Route::Block), &["a.claude.ai", "bzr.openai.com"]);
    check(&c, None, &["metrics.cursor.sh", "cursor.sh"]);
    c.groups.insert("claude".into(), false);
    check(&c, None, &["claude.ai", "a.claude.ai", "browser-intake-us5-datadoghq.com", "http-intake.logs.us5.datadoghq.com"]);
    check(&c, Some(Route::Block), &["bzr.openai.com"]);
    c.presets.insert("cursor".into(), true);
    check(&c, Some(Route::Block), &["metrics.cursor.sh", "ss-gtm.cursor.com"]);
    check(&c, Some(Route::Proxy), &["cursor.sh", "api2.cursor.sh"]);
}

#[test]
fn a_host_blocked_by_two_sets_stays_blocked_while_either_is_on() {
    let host = "browser-intake-us5-datadoghq.com";
    assert_eq!(every_set().filter(|g| g.blocked.contains(&host)).map(|g| g.id).collect::<Vec<_>>(), ["claude", "cursor"]);
    for (claude, cursor, want) in [(true, true, Some(Route::Block)), (true, false, Some(Route::Block)), (false, true, Some(Route::Block)), (false, false, None)] {
        let mut c = Config::default();
        c.groups.insert("claude".into(), claude);
        c.presets.insert("cursor".into(), cursor);
        check(&c, want, &[host]);
        // свой адрес главнее, сколько бы наборов его ни запрещало
        c.extra_domains = vec![host.into()];
        check(&c, Some(Route::Proxy), &[host]);
    }
}

#[test]
fn window_list_has_only_proxied_addresses() {
    let d = Config::default().domains();
    assert!(d.windows(2).all(|w| w[0] < w[1]), "по алфавиту и без повторов");
    assert!(d.iter().any(|h| h == "gemini.google.com"));
    for blocked in ["a.claude.ai", "bzr.openai.com", "http-intake.logs.us5.datadoghq.com"] {
        assert!(!d.iter().any(|h| h == blocked), "{blocked}");
    }
}

#[test]
fn pac_text_does_not_depend_on_the_order_of_own_addresses() {
    let pac = |own: &[&str]| build_pac(&Rules::new(&with_own(own)), 1);
    assert_eq!(pac(&["b.com", "a.com"]), pac(&["a.com", "b.com", "B.com."]));
}

/// Выполняет скрипт в JScript самой Windows — движке уровня ES3, как тот, что читает PAC. None — cscript нет.
fn jscript(source: &str) -> Option<Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pac.js");
    std::fs::write(&file, source).unwrap();
    let out = match std::process::Command::new("cscript").args(["//nologo", "//E:JScript"]).arg(&file).output() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        out => out.unwrap(),
    };
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success() && out.stderr.is_empty(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    Some(text.lines().map(str::to_string).collect())
}

#[test]
fn pac_in_windows_script_host_answers_like_the_rules() {
    let mut hosts: BTreeSet<String> = [
        "", ".", "localhost", "127.0.0.1", "1.2.3.4", "[::1]", "::1", "com", "example.com", "claude.ai..",
        "constructor", "toString", "hasOwnProperty", "__proto__", "x.constructor", "a.b.c.d.e.claude.ai",
    ]
    .iter()
    .map(|h| h.to_string())
    .collect();
    for (host, _) in every_set().flat_map(entries) {
        hosts.extend([host.to_string(), host.to_uppercase(), format!("{host}."), format!("x.{host}"), format!("not{host}"), format!("{host}.evil.com")]);
    }
    let own = with_own(&["a.claude.ai", "x.bzr.openai.com", "cursor.sh", "datadoghq.com", "1.2.3.4", "example.com"]);
    for c in [Config::default(), all_on(), own] {
        let rules = Rules::new(&c);
        let list = hosts.iter().map(|h| format!("\"{h}\"")).collect::<Vec<_>>().join(",");
        let source = format!(
            "{}var H = [{list}];\nfor (var i = 0; i < H.length; i++) WScript.Echo(FindProxyForURL(\"http://\" + H[i] + \"/\", H[i]));\n",
            build_pac(&rules, 18800)
        );
        let Some(answers) = jscript(&source) else {
            eprintln!("ПРОПУСК: cscript не найден, PAC в JScript не проверен");
            return;
        };
        assert_eq!(answers.len(), hosts.len());
        let wrong: BTreeMap<&String, &String> = hosts
            .iter()
            .zip(&answers)
            .filter(|(host, answer)| {
                let want = match rules.of(host) {
                    // без запасного DIRECT и для прокси, и для запрета: отличает их только релей
                    Some(Route::Proxy | Route::Block) => "PROXY 127.0.0.1:18800",
                    // в этих списках над запретами релея нет адресов из прокси, так что без них это «напрямую»
                    Some(Route::BlockInRelay) | None => "DIRECT",
                };
                answer.as_str() != want
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert!(!build_pac(&rules, 18800).contains("; DIRECT"), "адрес из списка не должен открываться мимо релея");
    }
}

#[test]
fn addresses_document_agrees_with_the_lists() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/addresses.md");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("нет {}: {e}", path.display()));
    let mut described = BTreeSet::new();
    for line in text.lines() {
        let Some(row) = line.trim().strip_prefix('|') else { continue };
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        // строки таблиц с адресом: в первой ячейке ровно один адрес в обратных кавычках
        let Some(host) = cells[0].strip_prefix('`').and_then(|c| c.strip_suffix('`')).filter(|h| !h.contains('`')) else { continue };
        assert!(cells.len() > 4, "мало столбцов: {line}");
        let (service, decision) = (cells[1].trim_matches('`'), cells[4]);
        assert!(["прокси", "блокировка", "блокировка в релее", "напрямую"].contains(&decision), "непонятное решение: {line}");
        if decision != "напрямую" {
            described.insert((service.to_string(), host.to_string(), decision.to_string()));
        }
    }
    let listed: BTreeSet<_> = every_set()
        .flat_map(|g| entries(g).map(|(host, decision)| (g.id.to_string(), host.to_string(), decision.to_string())))
        .collect();
    let missing: Vec<_> = listed.difference(&described).collect();
    let extra: Vec<_> = described.difference(&listed).collect();
    assert!(missing.is_empty() && extra.is_empty(), "нет в docs/addresses.md: {missing:#?}\nнет в hosts.rs: {extra:#?}");
}

/// RELAY-3: браузер и клиенты присылают национальный домен в punycode.
#[test]
fn own_national_domains_match_in_punycode() {
    let c = with_own(&["Пример.РФ", "https://сайт.пример.com/путь"]);
    check(&c, Some(Route::Proxy), &["xn--e1afmkfd.xn--p1ai", "www.xn--e1afmkfd.xn--p1ai", "xn--80aswg.xn--e1afmkfd.com"]);
    let pac = build_pac(&Rules::new(&c), 1);
    assert!(pac.contains(r#""xn--e1afmkfd.xn--p1ai":1"#), "{pac}");
    for typed in ["пример.рф", "xn--e1afmkfd.xn--p1ai"] {
        let answer = airoute_core::route::route_of(&c, typed).unwrap();
        assert_eq!((answer.route, answer.group), (airoute_contract::Decision::Proxy, None), "{typed}");
    }
    // такая кавычка превращается в обычную и ломала бы файл автонастройки целиком
    assert!(!build_pac(&Rules::new(&with_own(&["a\u{ff02}b.example"])), 1).contains(r#"a"b"#));
}

/// RELAY-7: адреса, на которые Claude и Antigravity шлют запросы к моделям через Google Cloud.
#[test]
fn google_cloud_inference_hosts_are_proxied() {
    check(&Config::default(), Some(Route::Proxy), &["claude.googleapis.com", "aiplatform.us.rep.googleapis.com", "aiplatform.eu.rep.googleapis.com"]);
    check(&Config::default(), None, &["rep.googleapis.com", "storage.us.rep.googleapis.com"]);
}
