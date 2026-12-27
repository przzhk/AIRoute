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
    assert_eq!(std::fs::read_to_string(&p).unwrap(), r#"{"http.proxy":8080,"http.proxySupport":{"a":[1,2]}}"#);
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
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "\u{feff}{\"model\":\"opus\"}");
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

/// Копий чужих настроек (в них бывают ключи API) не остаётся: ни новых, ни от прежних версий.
#[test]
fn no_copies_of_other_programs_settings() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (claude, cp) = store(d.path(), "claude");
    let (ag, ap) = store(d.path(), "antigravity");
    let backups = d.path().join("backups");
    std::fs::create_dir(&backups).unwrap();
    // прежняя версия оставила копию пустого файла и копию с ключом
    std::fs::write(backups.join("settings.json.before-airoute"), "{}\n").unwrap();
    std::fs::write(backups.join("antigravity-settings.json.before-airoute"), r#"{"key":"SECRET"}"#).unwrap();
    std::fs::write(&cp, "{}\n").unwrap();
    std::fs::write(&ap, r#"{"key":"SECRET"}"#).unwrap();
    sync_claude(&claude, &l, true, 18765).unwrap();
    sync_antigravity(&ag, &l, true, 18765).unwrap();
    let kept = || {
        std::fs::read_dir(&backups).unwrap().map(|f| {
            let f = f.unwrap();
            assert_eq!(f.metadata().unwrap().len(), 0, "{:?}", f.file_name());
            f.file_name().to_string_lossy().into_owned()
        }).collect::<Vec<_>>()
    };
    assert_eq!(kept(), ["settings.json.was-empty"]);
    sync_claude(&claude, &l, false, 18765).unwrap();
    sync_antigravity(&ag, &l, false, 18765).unwrap();
    // пустой файл человека остаётся, и метка больше не нужна
    assert_eq!(std::fs::read_to_string(&cp).unwrap(), "{}\n");
    assert_eq!(std::fs::read_to_string(&ap).unwrap(), r#"{"key":"SECRET"}"#);
    assert!(kept().is_empty());
}

/// Было: settings.json Claude Code переписывался целиком, без метки UTF-8, CRLF и отступов человека.
#[test]
fn claude_settings_come_back_byte_for_byte() {
    for text in [
        "\u{feff}{\r\n\t\"model\": \"opus\",\r\n\t\"env\": {\r\n\t\t\"FOO\": \"1\"\r\n\t}\r\n}\r\n",
        "{\r\n    \"model\": \"opus\"\r\n}",
        "{\"model\":\"opus\",\"env\":{\"HTTPS_PROXY\":\"http://corp:3128\",\"FOO\":\"1\"}}",
        "{\n  \"model\": \"opus\"\n}\n",
    ] {
        let d = tempfile::tempdir().unwrap();
        let l = ledger(d.path());
        let (s, p) = store(d.path(), "claude");
        std::fs::write(&p, text).unwrap();
        sync_claude(&s, &l, true, 18765).unwrap();
        let on = std::fs::read_to_string(&p).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(on.trim_start_matches('\u{feff}')).unwrap();
        assert_eq!(parsed["env"]["HTTPS_PROXY"], "http://127.0.0.1:18765", "{on:?}");
        assert_eq!(parsed["env"]["NO_PROXY"], "localhost,127.0.0.1,::1", "{on:?}");
        assert_eq!(on.starts_with('\u{feff}'), text.starts_with('\u{feff}'), "{on:?}");
        assert_eq!(on.matches('\n').count() == on.matches("\r\n").count(), text.contains("\r\n") || !text.contains('\n'), "{on:?}");
        sync_claude(&s, &l, false, 18765).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
    }
}

/// Было: переименование поверх файла теряло его атрибуты и права, а ссылку подменяло обычным файлом.
#[cfg(windows)]
#[test]
fn the_file_of_another_program_keeps_its_attributes() {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::io::Write;
    const HIDDEN: u32 = 0x2;
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "claude");
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).attributes(HIDDEN).open(&p).unwrap();
    f.write_all(b"{\"model\": \"opus\"}").unwrap();
    drop(f);
    sync_claude(&s, &l, true, 18765).unwrap();
    assert_ne!(std::fs::metadata(&p).unwrap().file_attributes() & HIDDEN, 0);
}

/// Ссылку на файл (dotfiles) не подменяем обычным файлом. Без права создавать ссылки проверять нечего.
#[cfg(windows)]
#[test]
fn a_linked_settings_file_stays_a_link() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "claude");
    let target = d.path().join("dotfiles.json");
    std::fs::write(&target, "{\"model\": \"opus\"}").unwrap();
    if std::os::windows::fs::symlink_file(&target, &p).is_err() {
        eprintln!("ПРОПУЩЕНО: нет права создавать символические ссылки");
        return;
    }
    sync_claude(&s, &l, true, 18765).unwrap();
    assert!(p.is_symlink());
    assert!(std::fs::read_to_string(&target).unwrap().contains("18765"));
    sync_claude(&s, &l, false, 18765).unwrap();
    assert!(p.is_symlink());
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"model\": \"opus\"}");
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
    assert_eq!(after, "{\"z\":1,\"y\":2,\"env\":{\"A\":\"1\",\"B\":\"2\"},\"x\":3}");
}

/// Включает и выключает Antigravity на файле с таким содержимым: что в нём, пока AIRoute включён, и что после.
fn antigravity_round_trip(body: &str) -> (String, String) {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "antigravity");
    std::fs::write(&p, body).unwrap();
    sync_antigravity(&s, &l, true, 18765).unwrap();
    let on = std::fs::read_to_string(&p).unwrap();
    let fields: serde_json::Value = serde_json::from_str(&strip_jsonc(on.trim_start_matches('\u{feff}'))).unwrap();
    assert_eq!((&fields["http.proxy"], &fields["http.proxySupport"]), (&"http://127.0.0.1:18765".into(), &"override".into()), "{on}");
    sync_antigravity(&s, &l, false, 18765).unwrap();
    (on, std::fs::read_to_string(&p).unwrap())
}

/// Было: при записи терялись все комментарии и оформление файла.
#[test]
fn antigravity_comments_and_layout_survive() {
    let body = "// мои настройки\n{\n    /* шрифт */\n    \"editor.fontSize\": 14, // крупнее\n    \"files.exclude\": { \"a}b\": true, /* , */ },\n\n    // конец\n}\n";
    let (on, off) = antigravity_round_trip(body);
    assert_eq!(on, body.replace("// конец\n}", "// конец\n    \"http.proxy\": \"http://127.0.0.1:18765\",\n    \"http.proxySupport\": \"override\",\n}"));
    assert_eq!(off, body);
}

/// Своё значение пользователя меняется на месте и возвращается; остальной файл прежний до байта.
#[test]
fn antigravity_file_is_restored_byte_for_byte() {
    for body in [
        "{\r\n\t\"http.proxy\": \"http://corp:1\", // рабочий\r\n\t\"b\": [1, 2]\r\n}",
        r#"{"a":1}"#,
        r#"{ "a": 1, "b": 2, }"#,
        "\u{feff}{\n  \"a\": 1 // последний\n}\n",
        r#"{"http\u002eproxy":"x","z":"\\\"//{"}"#,
        "{\n  \"http.proxySupport\": \"on\", \"a\": 1\n}\n/* хвост */",
    ] {
        assert_eq!(antigravity_round_trip(body).1, body);
    }
}

/// Чужие правки, сделанные, пока AIRoute включён, остаются при возврате.
#[test]
fn antigravity_edits_made_meanwhile_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "antigravity");
    std::fs::write(&p, "{\n  \"a\": 1\n}\n").unwrap();
    sync_antigravity(&s, &l, true, 18765).unwrap();
    let edited = std::fs::read_to_string(&p).unwrap().replace("\"override\"\n", "\"override\",\n  // новое\n  \"b\": 2\n");
    std::fs::write(&p, edited).unwrap();
    sync_antigravity(&s, &l, false, 18765).unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\n  \"a\": 1,\n  // новое\n  \"b\": 2\n}\n");
}

/// Комментарий перед своим полем не должен закомментировать соседнее.
#[test]
fn removing_a_field_never_moves_its_neighbour_into_a_comment() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = store(d.path(), "antigravity");
    sync_antigravity(&s, &l, true, 18765).unwrap();
    std::fs::write(&p, "{ // прокси\n  \"http.proxy\": \"http://127.0.0.1:18765\", \"b\": 2, \"http.proxySupport\": \"override\" }").unwrap();
    sync_antigravity(&s, &l, false, 18765).unwrap();
    let left: serde_json::Value = serde_json::from_str(&strip_jsonc(&std::fs::read_to_string(&p).unwrap())).unwrap();
    assert_eq!(left, serde_json::json!({"b": 2}));
}

/// Было: пустой "env" человека после выключения пропадал.
#[test]
fn an_empty_env_of_the_person_comes_back() {
    for text in ["{\"env\": {}, \"model\": \"x\"}", "{\"env\": {}}", "{\n  \"model\": \"x\",\n  \"env\": {}\n}\n"] {
        let d = tempfile::tempdir().unwrap();
        let l = ledger(d.path());
        let (s, p) = store(d.path(), "claude");
        std::fs::write(&p, text).unwrap();
        for _ in 0..2 {
            sync_claude(&s, &l, true, 18765).unwrap();
            assert!(std::fs::read_to_string(&p).unwrap().contains("HTTPS_PROXY"));
            sync_claude(&s, &l, false, 18765).unwrap();
            assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
        }
        assert_eq!(std::fs::read_dir(d.path().join("backups")).map_or(0, |files| files.count()), 0, "меток не остаётся");
    }
}
