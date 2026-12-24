//! Переход на 2.5: у программы один переключатель. Таблица перебирает все сочетания прежних полей.
//! Отдельный процесс: каталог настроек — временный (AIROUTE_HOME).

use airoute_core::config::{Config, Paused};

const ON: bool = true;
const NO: bool = false;

/// Старый config.json (2.4.1 пишет все поля). Группы claude, openai и antigravity выключены, чтобы было видно,
/// какие включил перенос; группа other и набор cursor включены, чтобы было видно, какие он выключил.
fn old_file(system_pac: bool, claude: bool, codex: bool, antigravity: bool, env: bool, paused: Option<[bool; 4]>) -> serde_json::Value {
    let mut v = serde_json::json!({
        "system_pac": system_pac, "claude_code": claude, "codex_cli": codex, "antigravity_settings": antigravity, "env_vars": env,
        "groups": {"claude": false, "openai": false, "antigravity": false, "other": true},
        "presets": {"cursor": true},
        "update_url": "https://example.com/latest.json",
    });
    if let Some(p) = paused {
        v["paused_integrations"] = serde_json::json!(p);
    }
    v
}

fn read(v: &serde_json::Value) -> Config {
    Config::parse_import(v.to_string().as_bytes()).unwrap()
}

/// Что получилось: главный выключатель, включённые группы и наборы, Antigravity, переменные окружения.
fn outcome(c: &Config) -> (bool, String, bool, bool) {
    let on: Vec<&str> = c.groups.iter().chain(&c.presets).filter(|(_, on)| **on).map(|(id, _)| id.as_str()).collect();
    (c.system_pac, on.join(" "), c.antigravity, c.env_vars)
}

/// Новый файл: прежних полей нет, повторное чтение ничего не меняет.
fn assert_settled(c: &Config) {
    let saved = serde_json::to_value(c).unwrap();
    for gone in ["claude_code", "codex_cli", "update_url"] {
        assert!(saved.get(gone).is_none(), "{gone}: {saved}");
    }
    assert_eq!(&read(&saved), c);
}

#[test]
fn every_combination_of_the_old_switches() {
    // (главный, Claude Code, Codex CLI, Antigravity, переменные) → (главный, что включено)
    let table: [(bool, bool, bool, bool, bool, bool, &str); 32] = [
        // ничего не подключено — ничего не меняется
        (NO, NO, NO, NO, NO, NO, "other cursor"),
        // только программы для терминала: главный включается, остаются только их группы
        (NO, ON, NO, NO, NO, ON, "claude"),
        (NO, NO, ON, NO, NO, ON, "openai"),
        (NO, ON, ON, NO, NO, ON, "claude openai"),
        // Antigravity без главного: то же самое со своей группой
        (NO, NO, NO, ON, NO, ON, "antigravity"),
        (NO, ON, NO, ON, NO, ON, "antigravity claude"),
        (NO, NO, ON, ON, NO, ON, "antigravity openai"),
        (NO, ON, ON, ON, NO, ON, "antigravity claude openai"),
        // переменные окружения без главного: через них шли все включённые адреса, группы остаются
        (NO, NO, NO, NO, ON, ON, "other cursor"),
        (NO, ON, NO, NO, ON, ON, "claude other cursor"),
        (NO, NO, ON, NO, ON, ON, "openai other cursor"),
        (NO, ON, ON, NO, ON, ON, "claude openai other cursor"),
        (NO, NO, NO, ON, ON, ON, "antigravity other cursor"),
        (NO, ON, NO, ON, ON, ON, "antigravity claude other cursor"),
        (NO, NO, ON, ON, ON, ON, "antigravity openai other cursor"),
        (NO, ON, ON, ON, ON, ON, "antigravity claude openai other cursor"),
        // главный включён: только добавляются группы программ для терминала
        (ON, NO, NO, NO, NO, ON, "other cursor"),
        (ON, ON, NO, NO, NO, ON, "claude other cursor"),
        (ON, NO, ON, NO, NO, ON, "openai other cursor"),
        (ON, ON, ON, NO, NO, ON, "claude openai other cursor"),
        (ON, NO, NO, ON, NO, ON, "other cursor"),
        (ON, ON, NO, ON, NO, ON, "claude other cursor"),
        (ON, NO, ON, ON, NO, ON, "openai other cursor"),
        (ON, ON, ON, ON, NO, ON, "claude openai other cursor"),
        (ON, NO, NO, NO, ON, ON, "other cursor"),
        (ON, ON, NO, NO, ON, ON, "claude other cursor"),
        (ON, NO, ON, NO, ON, ON, "openai other cursor"),
        (ON, ON, ON, NO, ON, ON, "claude openai other cursor"),
        (ON, NO, NO, ON, ON, ON, "other cursor"),
        (ON, ON, NO, ON, ON, ON, "claude other cursor"),
        (ON, NO, ON, ON, ON, ON, "openai other cursor"),
        (ON, ON, ON, ON, ON, ON, "claude openai other cursor"),
    ];
    let mut seen = std::collections::HashSet::new();
    for (pac, claude, codex, antigravity, env, main, groups) in table {
        seen.insert((pac, claude, codex, antigravity, env));
        let c = read(&old_file(pac, claude, codex, antigravity, env, None));
        let row = format!("{pac} {claude} {codex} {antigravity} {env}");
        assert_eq!(outcome(&c), (main, groups.to_string(), antigravity, env), "{row}");
        assert_eq!((c.claude_code(), c.codex_cli()), (main && groups.contains("claude"), main && groups.contains("openai")), "{row}");
        assert_eq!(c.paused_integrations, None, "{row}");
        assert_settled(&c);
    }
    assert_eq!(seen.len(), 32);
}

#[test]
fn a_pause_stays_a_pause_in_every_combination() {
    // что было включено до паузы [Claude Code, Codex CLI, Antigravity, переменные] → группы после переноса
    let table: [(bool, bool, bool, bool, &str); 16] = [
        (NO, NO, NO, NO, "other cursor"),
        (NO, NO, NO, ON, "other cursor"),
        (NO, NO, ON, NO, "other cursor"),
        (NO, NO, ON, ON, "other cursor"),
        (NO, ON, NO, NO, "openai other cursor"),
        (NO, ON, NO, ON, "openai other cursor"),
        (NO, ON, ON, NO, "openai other cursor"),
        (NO, ON, ON, ON, "openai other cursor"),
        (ON, NO, NO, NO, "claude other cursor"),
        (ON, NO, NO, ON, "claude other cursor"),
        (ON, NO, ON, NO, "claude other cursor"),
        (ON, NO, ON, ON, "claude other cursor"),
        (ON, ON, NO, NO, "claude openai other cursor"),
        (ON, ON, NO, ON, "claude openai other cursor"),
        (ON, ON, ON, NO, "claude openai other cursor"),
        (ON, ON, ON, ON, "claude openai other cursor"),
    ];
    for (claude, codex, antigravity, env, groups) in table {
        let row = format!("{claude} {codex} {antigravity} {env}");
        let mut c = read(&old_file(NO, NO, NO, NO, NO, Some([claude, codex, antigravity, env])));
        assert_eq!(outcome(&c), (NO, groups.to_string(), NO, NO), "{row}");
        let saved = serde_json::to_value(&c).unwrap();
        assert_eq!(saved["paused_integrations"], serde_json::json!([antigravity, env]), "{row}");
        assert_settled(&c);
        // продолжение после паузы
        c.power(true);
        assert_eq!(outcome(&c), (ON, groups.to_string(), antigravity, env), "{row}");
        assert_eq!((c.claude_code(), c.codex_cli()), (claude, codex), "{row}");
    }
}

/// В новом файле прежних полей нет: выключенное остаётся выключенным, что бы ни было отмечено.
#[test]
fn new_files_are_left_alone() {
    let c = read(&serde_json::json!({"system_pac": false, "antigravity_settings": true, "env_vars": true}));
    assert_eq!((c.system_pac, c.antigravity, c.env_vars), (NO, ON, ON));
    let paused = read(&serde_json::json!({"paused_integrations": [true, false]}));
    assert_eq!(paused.paused_integrations.map(|p| (p.antigravity, p.env_vars)), Some((ON, NO)));
    assert!(Config::parse_import(br#"{"paused_integrations": [true]}"#).is_err());
    assert_eq!(Paused::default().antigravity, NO);
}

#[test]
fn check_interval_is_kept_and_capped() {
    for (saved, want) in [(0, 0), (1, 1), (5, 5), (10, 10), (60, 60), (1440, 1440), (100_000, 1440)] {
        assert_eq!(read(&serde_json::json!({"auto_check_min": saved})).auto_check_min, want, "{saved}");
    }
}

#[test]
fn saved_file_is_migrated_on_every_read_and_loses_old_fields_on_save() {
    let dir = tempfile::tempdir().unwrap();
    std::env::set_var("AIROUTE_HOME", dir.path());
    let path = airoute_core::config::config_path();
    std::fs::write(&path, old_file(NO, ON, NO, NO, NO, None).to_string()).unwrap();
    for _ in 0..2 {
        let c = Config::load().unwrap();
        assert!(c.claude_code() && !c.codex_cli());
    }
    Config::update(|c| {
        c.failover = false;
        Ok(())
    })
    .unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(!saved.contains("claude_code") && !saved.contains("update_url"), "{saved}");
    // человек выключил AIRoute: при следующем чтении он не включится сам
    Config::update(|c| {
        c.system_pac = false;
        Ok(())
    })
    .unwrap();
    assert!(!Config::load().unwrap().system_pac);
}
