//! Поля в settings.json Claude Code и Antigravity: что возвращается, что не трогается. Всё на временных файлах.

use airoute_core::integrations::{strip_jsonc, sync_antigravity, sync_claude, JsonFieldStore};
use airoute_core::owned::Ledger;
use std::path::{Path, PathBuf};

fn store(d: &Path, ns: &str) -> (JsonFieldStore, PathBuf) {
    let p = d.join(ns).join("settings.json");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    let claude = ns == "claude";
    let s = JsonFieldStore { ns: ns.into(), path: p.clone(), jsonc: !claude, parent: claude.then(|| "env".into()), backup_dir: d.join("backups") };
    (s, p)
}

fn ledger(d: &Path) -> Ledger {
    Ledger::at(d.join("owned.json"))
}

#[test]
fn restore_keeps_number_and_object_values() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "antigravity");
    std::fs::write(&p, r#"{"http.proxy":8080,"http.proxySupport":{"a":[1,2]}}"#).unwrap();
    sync_antigravity(&s, &l, true, 18765).unwrap();
    sync_antigravity(&s, &l, false, 18765).unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\n  \"http.proxy\": 8080,\n  \"http.proxySupport\": {\n    \"a\": [\n      1,\n      2\n    ]\n  }\n}\n");
}

#[test]
fn emptied_env_object_is_removed_and_bom_is_accepted() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "claude");
    std::fs::write(&p, "\u{feff}{\"model\":\"opus\"}").unwrap();
    sync_claude(&s, &l, true, 18765).unwrap();
    assert!(std::fs::read_to_string(&p).unwrap().contains("\"HTTPS_PROXY\": \"http://127.0.0.1:18765\""));
    sync_claude(&s, &l, false, 18765).unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\n  \"model\": \"opus\"\n}\n");
}

#[test]
fn env_that_is_not_an_object_is_an_error_and_the_file_is_untouched() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "claude");
    std::fs::write(&p, r#"{"env":5}"#).unwrap();
    let e = sync_claude(&s, &l, true, 18765).unwrap_err();
    assert!(e.contains("поле env не объект"), "{e}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), r#"{"env":5}"#);
}

#[test]
fn strip_jsonc_keeps_strings_and_survives_unterminated_comment() {
    assert_eq!(strip_jsonc(r#"{"a":",]","b":"//x /*y*/",}"#), r#"{"a":",]","b":"//x /*y*/"}"#);
    assert_eq!(strip_jsonc("{\"a\":1} /* no end"), "{\"a\":1} ");
}

/// Было: у Claude Code и Antigravity одно имя резервной копии, и вторая копия не делалась.
#[test]
fn backups_of_both_programs() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (claude, cp) = store(d.path(), "claude");
    let (ag, ap) = store(d.path(), "antigravity");
    std::fs::write(&cp, r#"{"who":"claude"}"#).unwrap();
    std::fs::write(&ap, "{\"who\":\"antigravity\", // мой комментарий\n}").unwrap();
    sync_claude(&claude, &l, true, 18765).unwrap();
    sync_antigravity(&ag, &l, true, 18765).unwrap();
    let read = |name: &str| std::fs::read_to_string(d.path().join("backups").join(name)).unwrap();
    assert_eq!(read("settings.json.before-airoute"), r#"{"who":"claude"}"#);
    assert_eq!(read("antigravity-settings.json.before-airoute"), "{\"who\":\"antigravity\", // мой комментарий\n}");
}

/// Было: при удалении своего поля порядок остальных ключей пользователя менялся (swap_remove).
#[test]
fn key_order_after_restore() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "claude");
    std::fs::write(&p, r#"{"z":1,"y":2}"#).unwrap();
    sync_claude(&s, &l, true, 18765).unwrap();
    // пользователь, пока AIRoute включён, дописал свои поля после наших
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v["env"]["A"] = "1".into();
    v["env"]["B"] = "2".into();
    v["x"] = 3.into();
    std::fs::write(&p, v.to_string()).unwrap();
    sync_claude(&s, &l, false, 18765).unwrap();
    let after = std::fs::read_to_string(&p).unwrap();
    assert_eq!(after, "{\n  \"z\": 1,\n  \"y\": 2,\n  \"env\": {\n    \"A\": \"1\",\n    \"B\": \"2\"\n  },\n  \"x\": 3\n}\n");
}
