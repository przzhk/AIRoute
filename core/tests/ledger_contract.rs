//! Договор учёта owned.json: формат файла, порядок «запись → изменение → проверка», снятие.
//! Только временные файлы и хранилища в памяти; настройки Windows не меняются.

use airoute_core::owned::{Ledger, Released, Store};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

/// Хранилище в памяти: считает записи, умеет отказывать и «не замечать» записанное.
struct Mem {
    ns: &'static str,
    vals: RefCell<HashMap<String, String>>,
    sets: Cell<u32>,
    fail: Cell<bool>,
    deaf: Cell<bool>,
}

impl Mem {
    fn new(pairs: &[(&str, &str)]) -> Mem {
        let vals = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Mem { ns: "env", vals: RefCell::new(vals), sets: Cell::new(0), fail: Cell::new(false), deaf: Cell::new(false) }
    }
    fn val(&self, k: &str) -> Option<String> {
        self.vals.borrow().get(k).cloned()
    }
    fn put(&self, k: &str, v: &str) {
        self.vals.borrow_mut().insert(k.into(), v.into());
    }
}

impl Store for Mem {
    fn ns(&self) -> String {
        self.ns.into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.val(key))
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        self.sets.set(self.sets.get() + 1);
        if self.fail.get() {
            return Err("запись запрещена".into());
        }
        if !self.deaf.get() {
            match v {
                Some(v) => self.vals.borrow_mut().insert(key.into(), v.into()),
                None => self.vals.borrow_mut().remove(key),
            };
        }
        Ok(())
    }
}

fn ledger() -> (tempfile::TempDir, Ledger) {
    let d = tempfile::tempdir().unwrap();
    let l = Ledger::at(d.path().join("owned.json"));
    (d, l)
}

fn file(l: &Ledger) -> Value {
    serde_json::from_slice(&std::fs::read(l.path()).unwrap()).unwrap()
}

#[test]
fn reads_existing_owned_json() {
    let (_d, l) = ledger();
    // файл прежней версии: без version, original = null, незавершённая смена значения (previous)
    let body = r#"{"entries":{
        "env:A":{"original":null,"applied":"ours"},
        "env:B":{"original":"","applied":"ours"},
        "env:C":{"original":"corp","applied":"new","previous":"old"},
        "env:D":{"original":"was","applied":"new","previous":"old"}}}"#;
    std::fs::write(l.path(), body).unwrap();
    let s = Mem::new(&[("A", "ours"), ("B", "ours"), ("C", "old"), ("D", "new")]);
    for k in ["A", "B", "C", "D"] {
        assert_eq!(l.release(&s, k).unwrap(), Released::Restored, "{k}");
    }
    assert_eq!((s.val("A"), s.val("B"), s.val("C"), s.val("D")), (None, Some("".into()), Some("corp".into()), Some("was".into())));
    assert_eq!(file(&l), json!({"version": 0, "entries": {}}));
}

#[test]
fn written_shape() {
    let (_d, l) = ledger();
    let s = Mem::new(&[]);
    l.apply(&s, "A", "ours").unwrap();
    let v = file(&l);
    let text = std::fs::read_to_string(l.path()).unwrap();
    assert!(text.starts_with("{\n  \"version\": 0,\n  \"entries\": {\n    \"env:A\": {\n      \"original\": null,\n      \"applied\": \""), "{text}");
    assert_eq!(v["entries"]["env:A"].as_object().unwrap().keys().collect::<Vec<_>>(), ["original", "applied"]);
    // своё значение — не секрет и читается без DPAPI
    assert_eq!(v["entries"]["env:A"]["applied"], "ours");
    // после неудачной записи в систему остаётся previous
    s.fail.set(true);
    assert_eq!(l.apply(&s, "A", "next").unwrap_err(), "запись запрещена");
    assert_eq!(file(&l)["entries"]["env:A"].as_object().unwrap().keys().collect::<Vec<_>>(), ["original", "applied", "previous"]);
    s.fail.set(false);
    l.apply(&s, "A", "next").unwrap();
    assert!(file(&l)["entries"]["env:A"].get("previous").is_none());
}

/// Windows разучилась расшифровывать: там, где исходного значения не было, своё всё равно снимается.
#[cfg(windows)]
#[test]
fn a_value_that_was_absent_is_removed_without_dpapi() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "W")]);
    std::fs::write(l.path(), r#"{"entries":{"env:K":{"original":null,"applied":"W"}}}"#).unwrap();
    assert_eq!(l.release(&s, "K").unwrap(), Released::Restored);
    assert_eq!(s.val("K"), None);
}

/// Зашифрованное прежними версиями один раз переписывается открытым.
#[cfg(windows)]
#[test]
fn an_encrypted_own_value_is_rewritten_in_clear() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "W")]);
    let old = airoute_core::platform::try_protect("W").unwrap();
    std::fs::write(l.path(), format!(r#"{{"entries":{{"env:K":{{"original":null,"applied":"{old}"}}}}}}"#)).unwrap();
    l.apply(&s, "K", "W").unwrap();
    assert_eq!(file(&l)["entries"]["env:K"]["applied"], "W");
}

#[test]
fn chain_of_failed_applies_still_restores_the_original() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "A")]);
    l.apply(&s, "K", "B").unwrap();
    s.fail.set(true);
    assert!(l.apply(&s, "K", "C").is_err());
    assert!(l.apply(&s, "K", "D").is_err());
    s.fail.set(false);
    l.apply(&s, "K", "D").unwrap();
    assert_eq!(l.release(&s, "K").unwrap(), Released::Restored);
    assert_eq!(s.val("K").as_deref(), Some("A"));
}

#[test]
fn user_change_then_reapply_same_want() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "orig")]);
    l.apply(&s, "K", "W").unwrap();
    s.put("K", "U");
    l.apply(&s, "K", "W").unwrap();
    assert_eq!(s.val("K").as_deref(), Some("W"));
    l.release(&s, "K").unwrap();
    assert_eq!(s.val("K").as_deref(), Some("U"));
}

#[test]
fn unchanged_reapply_does_not_set_and_still_restores() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "orig")]);
    l.apply(&s, "K", "W").unwrap();
    let written = std::fs::read(l.path()).unwrap();
    let stamp = std::fs::metadata(l.path()).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    for _ in 0..3 {
        l.apply(&s, "K", "W").unwrap();
    }
    assert_eq!(s.sets.get(), 1);
    assert_eq!(std::fs::read(l.path()).unwrap(), written);
    assert_eq!(std::fs::metadata(l.path()).unwrap().modified().unwrap(), stamp, "файл не переписывался");
    assert_eq!(l.original(&s, "K").unwrap(), Some(Some("orig".into())));
    l.release(&s, "K").unwrap();
    assert_eq!(s.val("K").as_deref(), Some("orig"));
}

#[test]
fn apply_errors_on_read_back_mismatch() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "orig")]);
    s.deaf.set(true);
    assert_eq!(l.apply(&s, "K", "W").unwrap_err(), "Не удалось подтвердить изменение K");
    assert!(l.has(&s, "K").unwrap());
    assert_eq!(s.val("K").as_deref(), Some("orig"));
}

#[test]
fn release_keeps_entry_on_read_back_mismatch() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "orig")]);
    l.apply(&s, "K", "W").unwrap();
    s.deaf.set(true);
    assert_eq!(l.release(&s, "K").unwrap_err(), "Не удалось подтвердить восстановление K");
    assert!(l.has(&s, "K").unwrap());
    s.deaf.set(false);
    assert_eq!(l.release(&s, "K").unwrap(), Released::Restored);
}

#[cfg(windows)]
#[test]
fn undecryptable_entry_is_error_and_kept() {
    let (_d, l) = ledger();
    let s = Mem::new(&[("K", "W")]);
    for body in [r#"{"entries":{"env:K":{"original":"dpapi:AAAA","applied":"W"}}}"#, r#"{"entries":{"env:K":{"original":"o","applied":"dpapi:AAAA"}}}"#] {
        std::fs::write(l.path(), body).unwrap();
        for result in [l.apply(&s, "K", "W").unwrap_err(), l.release(&s, "K").unwrap_err()] {
            assert_eq!(result, "не удалось расшифровать сохранённое исходное значение");
        }
        assert_eq!(std::fs::read_to_string(l.path()).unwrap(), body);
        assert_eq!(s.val("K").as_deref(), Some("W"));
    }
}
