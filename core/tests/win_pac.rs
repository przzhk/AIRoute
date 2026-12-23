//! Системный прокси в учёте: что считается нашим и что возвращается. Чистые функции, WinINet не вызывается.
#![cfg(windows)]

use airoute_core::owned::Store;
use airoute_core::platform::PacStore;
use serde_json::{json, Value};

fn v(flags: u32, server: &str, url: &str) -> String {
    json!({"flags": flags, "server": server, "bypass": server, "url": url}).to_string()
}

#[test]
fn ownership_is_decided_by_the_address_only() {
    assert!(PacStore.owns("pac", Some(&v(11, "changed", "ours")), &v(5, "s", "ours")));
    assert!(!PacStore.owns("pac", Some(&v(5, "s", "other")), &v(5, "s", "ours")));
    assert!(!PacStore.owns("pac", None, &v(5, "s", "ours")));
    assert!(!PacStore.owns("pac", Some("{"), &v(5, "s", "ours")));
}

#[test]
fn restore_keeps_what_the_user_changed() {
    // (исходные флаги, текущие, наши) -> возвращаемые
    for (original, current, applied, result, what) in [
        (1, 5, 5, 1, "ничего не меняли"),
        (9, 5, 5, 9, "автоопределение было включено"),
        (1, 7, 5, 3, "пользователь включил ручной прокси"),
        (9, 1, 5, 9, "пользователь выключил сценарий"),
        (5, 1, 5, 1, "сценарий был и до нас, пользователь выключил"),
        (1, 13, 5, 9, "пользователь включил автоопределение"),
    ] {
        let got = PacStore.restore_value(Some(v(original, "old", "prior")), Some(&v(current, "new", "ours")), &v(applied, "old", "ours")).unwrap().unwrap();
        let got: Value = serde_json::from_str(&got).unwrap();
        assert_eq!(got, json!({"flags": result, "server": "new", "bypass": "new", "url": "prior"}), "{what}");
    }
    assert_eq!(PacStore.restore_value(None, Some(&v(5, "", "u")), &v(5, "", "u")).unwrap_err(), "Нет резервной копии PAC");
}

/// Пропуск записи при неизменном значении не меняет то, что вернётся при выключении:
/// сервер и исключения всё равно берутся из текущих настроек.
#[test]
fn unchanged_reapply_restores_the_same_as_a_rewrite() {
    use airoute_core::owned::{Ledger, Released};
    use std::cell::RefCell;

    struct Pac(RefCell<String>);
    impl Store for Pac {
        fn ns(&self) -> String { PacStore.ns() }
        fn get(&self, _: &str) -> Result<Option<String>, String> { Ok(Some(self.0.borrow().clone())) }
        fn set(&self, _: &str, v: Option<&str>) -> Result<(), String> {
            self.0.replace(v.unwrap().into());
            Ok(())
        }
        fn owns(&self, key: &str, cur: Option<&str>, applied: &str) -> bool { PacStore.owns(key, cur, applied) }
        fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
            PacStore.restore_value(original, cur, applied)
        }
    }

    let d = tempfile::tempdir().unwrap();
    let l = Ledger::at(d.path().join("owned.json"));
    let s = Pac(RefCell::new(v(9, "old", "prior")));
    let ours = v(5, "old", "ours");
    l.apply(&s, "pac", &ours, false).unwrap();
    let written = std::fs::read(l.path()).unwrap();
    l.apply(&s, "pac", &ours, false).unwrap();
    assert_eq!(std::fs::read(l.path()).unwrap(), written);
    s.0.replace(v(7, "typed later", "ours"));
    assert_eq!(l.release(&s, "pac").unwrap(), Released::Restored);
    let got: Value = serde_json::from_str(&s.0.borrow()).unwrap();
    assert_eq!(got, json!({"flags": 11, "server": "typed later", "bypass": "typed later", "url": "prior"}));
}
