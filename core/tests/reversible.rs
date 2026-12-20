//! Обратимость настроек (P1-01, P1-02, P1-04): AIRoute трогает только то, что поставил сам,
//! и при выключении возвращает исходные значения. Всё на временных файлах и в памяти:
//! реальные настройки Windows, Claude Code и Antigravity не меняются.

use airoute_core::integrations::{path_with, sync_antigravity, sync_claude, sync_env, JsonFieldStore};
use airoute_core::owned::{Ledger, Released, Store};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Переменные окружения пользователя в памяти.
#[derive(Default)]
struct Env {
    vals: Mutex<HashMap<String, String>>,
}
impl Env {
    fn with(pairs: &[(&str, &str)]) -> Env {
        let e = Env::default();
        for (k, v) in pairs {
            e.vals.lock().unwrap().insert(k.to_string(), v.to_string());
        }
        e
    }
    fn get_v(&self, k: &str) -> Option<String> {
        self.vals.lock().unwrap().get(k).cloned()
    }
    fn put(&self, k: &str, v: &str) {
        self.vals.lock().unwrap().insert(k.into(), v.into());
    }
}
impl Store for Env {
    fn ns(&self) -> String {
        "env".into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.get_v(key))
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        let mut m = self.vals.lock().unwrap();
        match v {
            Some(v) => m.insert(key.into(), v.into()),
            None => m.remove(key),
        };
        Ok(())
    }
}

fn ledger(d: &Path) -> Ledger {
    Ledger::at(d.join("state").join("owned.json"))
}

fn claude(d: &Path) -> (JsonFieldStore, PathBuf) {
    let p = d.join(".claude").join("settings.json");
    (JsonFieldStore { ns: "claude".into(), path: p.clone(), jsonc: false, parent: Some("env".into()), backup_dir: d.join("backups") }, p)
}

fn antigravity(d: &Path) -> (JsonFieldStore, PathBuf) {
    let p = d.join("Antigravity").join("User").join("settings.json");
    (JsonFieldStore { ns: "antigravity".into(), path: p.clone(), jsonc: true, parent: None, backup_dir: d.join("backups") }, p)
}

fn json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&airoute_core::integrations::strip_jsonc(&std::fs::read_to_string(p).unwrap())).unwrap()
}

// ---------- сценарий A: чистая установка ----------

#[test]
fn a_first_start_without_features_changes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTP_PROXY", "http://127.0.0.1:7890"), ("HTTPS_PROXY", "http://127.0.0.1:10809"), ("NO_PROXY", "corp.local")]);
    let (cs, cp) = claude(d.path());
    std::fs::create_dir_all(cp.parent().unwrap()).unwrap();
    let claude_body = r#"{"env":{"HTTPS_PROXY":"http://127.0.0.1:10809"},"model":"opus"}"#;
    std::fs::write(&cp, claude_body).unwrap();
    let (ags, ap) = antigravity(d.path());
    std::fs::create_dir_all(ap.parent().unwrap()).unwrap();
    let ag_body = "{\n // свой прокси\n \"http.proxy\": \"http://127.0.0.1:7890\",\n}\n";
    std::fs::write(&ap, ag_body).unwrap();

    // запуск с выключенными интеграциями, закрытие, ещё один запуск
    for _ in 0..2 {
        sync_env(&env, &l, false, 18765).unwrap();
        sync_claude(&cs, &l, false, 18765).unwrap();
        sync_antigravity(&ags, &l, false, 18765).unwrap();
    }
    assert_eq!(env.get_v("HTTP_PROXY").as_deref(), Some("http://127.0.0.1:7890"));
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:10809"));
    assert_eq!(env.get_v("NO_PROXY").as_deref(), Some("corp.local"));
    assert_eq!(std::fs::read_to_string(&cp).unwrap(), claude_body, "settings.json Claude Code не переписан");
    assert_eq!(std::fs::read_to_string(&ap).unwrap(), ag_body, "settings.json Antigravity не переписан");
    assert!(!l.path().exists());
    assert!(!d.path().join("backups").exists());
}

// ---------- сценарий B: сосуществование со сторонним прокси ----------

#[test]
fn b_third_party_local_proxy_is_restored() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTP_PROXY", "http://127.0.0.1:7890"), ("HTTPS_PROXY", "http://127.0.0.1:10809")]);
    sync_env(&env, &l, true, 18765).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:18765"));
    assert_eq!(env.get_v("NO_PROXY").as_deref(), Some("localhost,127.0.0.1,::1"));
    sync_env(&env, &l, false, 18765).unwrap();
    assert_eq!(env.get_v("HTTP_PROXY").as_deref(), Some("http://127.0.0.1:7890"));
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:10809"));
    assert_eq!(env.get_v("NO_PROXY"), None, "NO_PROXY не было — и не стало");

    let (cs, cp) = claude(d.path());
    std::fs::create_dir_all(cp.parent().unwrap()).unwrap();
    std::fs::write(&cp, r#"{"env":{"HTTPS_PROXY":"http://127.0.0.1:10809","FOO":"1"},"model":"opus"}"#).unwrap();
    sync_claude(&cs, &l, true, 18765).unwrap();
    assert_eq!(json(&cp)["env"]["HTTPS_PROXY"], "http://127.0.0.1:18765");
    // пользователь, пока AIRoute включён, добавил своё поле
    let mut v = json(&cp);
    v["permissions"] = serde_json::json!({"allow": ["Bash"]});
    std::fs::write(&cp, v.to_string()).unwrap();
    sync_claude(&cs, &l, false, 18765).unwrap();
    let v = json(&cp);
    assert_eq!(v["env"]["HTTPS_PROXY"], "http://127.0.0.1:10809");
    assert!(v["env"].get("HTTP_PROXY").is_none() && v["env"].get("NO_PROXY").is_none());
    assert_eq!(v["env"]["FOO"], "1");
    assert_eq!(v["model"], "opus");
    assert_eq!(v["permissions"]["allow"][0], "Bash", "независимые поля сохранены");
}

#[test]
fn b_antigravity_jsonc_restored() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = antigravity(d.path());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "{\n // c\n \"editor.fontSize\": 14, /* x */\n \"http.proxy\": \"http://127.0.0.1:7890\",\n \"url\": \"http://a//b\",\n}\n").unwrap();
    sync_antigravity(&s, &l, true, 18800).unwrap();
    let v = json(&p);
    assert_eq!(v["http.proxy"], "http://127.0.0.1:18800");
    assert_eq!(v["http.proxySupport"], "override");
    sync_antigravity(&s, &l, false, 18800).unwrap();
    let v = json(&p);
    assert_eq!(v["http.proxy"], "http://127.0.0.1:7890");
    assert!(v.get("http.proxySupport").is_none());
    assert_eq!(v["editor.fontSize"], 14);
    assert_eq!(v["url"], "http://a//b");
}

// ---------- P1-02: исходные значения ----------

#[test]
fn corporate_proxy_no_proxy_empty_and_absent_values() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "http://proxy.corp:3128"), ("HTTP_PROXY", ""), ("NO_PROXY", ".corp.local,10.0.0.0/8")]);
    sync_env(&env, &l, true, 18765).unwrap();
    sync_env(&env, &l, true, 18765).unwrap(); // ON → ON
    sync_env(&env, &l, true, 18766).unwrap(); // смена порта (новый прокси/перезапуск)
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:18766"));
    // перезапуск AIRoute: новый объект учёта
    let l2 = Ledger::at(l.path());
    sync_env(&env, &l2, false, 18766).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://proxy.corp:3128"));
    assert_eq!(env.get_v("HTTP_PROXY").as_deref(), Some(""), "пустое значение вернулось пустым");
    assert_eq!(env.get_v("NO_PROXY").as_deref(), Some(".corp.local,10.0.0.0/8"));
    // повторное выключение идемпотентно
    sync_env(&env, &l2, false, 18766).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://proxy.corp:3128"));
}

#[test]
fn originals_are_not_stored_in_plain_text_on_windows() {
    // на Windows исходные значения шифруются DPAPI; здесь проверяем, что учёт хотя бы не путает их местами
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "http://user:pw@proxy.corp:3128")]);
    sync_env(&env, &l, true, 18765).unwrap();
    assert_eq!(l.original(&env, "HTTPS_PROXY").unwrap(), Some(Some("http://user:pw@proxy.corp:3128".into())));
    if cfg!(windows) {
        let raw = std::fs::read_to_string(l.path()).unwrap();
        assert!(!raw.contains("pw@proxy.corp"), "{raw}");
    }
}

// ---------- сценарий I: ручное вмешательство ----------

#[test]
fn i_user_changes_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "http://old:1")]);
    sync_env(&env, &l, true, 18765).unwrap();
    env.put("HTTPS_PROXY", "http://user-chose:2");
    sync_env(&env, &l, false, 18765).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://user-chose:2"));
}

// ---------- сценарий D: аварийное завершение ----------

#[test]
fn d_crash_then_start_with_feature_off_restores() {
    let d = tempfile::tempdir().unwrap();
    let env = Env::with(&[("HTTPS_PROXY", "http://corp:8080")]);
    {
        let l = ledger(d.path());
        sync_env(&env, &l, true, 18765).unwrap();
        // процесс «упал»: никакого выключения
    }
    let l = ledger(d.path());
    sync_env(&env, &l, false, 0).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://corp:8080"));
    assert_eq!(env.get_v("HTTP_PROXY"), None);
}

#[test]
fn d_crash_then_start_with_feature_on_keeps_original() {
    let d = tempfile::tempdir().unwrap();
    let env = Env::with(&[("HTTPS_PROXY", "http://corp:8080")]);
    sync_env(&env, &ledger(d.path()), true, 18765).unwrap();
    // новый запуск выбрал другой порт
    sync_env(&env, &ledger(d.path()), true, 18770).unwrap();
    sync_env(&env, &ledger(d.path()), false, 18770).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://corp:8080"));
}

// ---------- перенос со старых версий ----------

#[test]
fn same_address_without_provenance_is_preserved() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    // Без записи адрес мог принадлежать другому приложению.
    let env = Env::with(&[("HTTPS_PROXY", "http://127.0.0.1:18765"), ("HTTP_PROXY", "http://127.0.0.1:18765")]);
    sync_env(&env, &l, true, 18765).unwrap();
    sync_env(&env, &l, false, 18765).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:18765"));
    assert_eq!(env.get_v("HTTP_PROXY").as_deref(), Some("http://127.0.0.1:18765"));
    // а чужой локальный порт без учёта — не наш
    let env = Env::with(&[("HTTPS_PROXY", "http://127.0.0.1:7890")]);
    sync_env(&env, &l, true, 18765).unwrap();
    sync_env(&env, &l, false, 18765).unwrap();
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:7890"));
}

// ---------- сценарий H: ошибки файловой системы ----------

#[test]
fn h_broken_settings_file_is_not_overwritten() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let (s, p) = claude(d.path());
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "{ broken").unwrap();
    assert!(sync_claude(&s, &l, true, 18765).is_err());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{ broken");
}

#[test]
fn h_ledger_cannot_be_written_system_untouched() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("state"), b"not a dir").unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "http://corp:1")]);
    assert!(sync_env(&env, &l, true, 18765).is_err());
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://corp:1"));
    assert_eq!(env.get_v("HTTP_PROXY"), None);
}

#[test]
fn h_corrupted_ledger_reports_and_keeps_system() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "http://corp:1")]);
    sync_env(&env, &l, true, 18765).unwrap();
    std::fs::write(l.path(), b"garbage").unwrap();
    let e = sync_env(&env, &l, false, 18765).unwrap_err();
    assert!(e.contains("повреждён"), "{e}");
    assert_eq!(env.get_v("HTTPS_PROXY").as_deref(), Some("http://127.0.0.1:18765"), "ничего не тронуто до исправления файла");
}

// ---------- PATH для Codex CLI ----------

#[test]
fn path_only_our_dir_changes() {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let ours = Path::new("/home/u/.codex-proxy/bin");
    let cur = ["/a", "", "/b"].join(sep);
    assert_eq!(path_with(&cur, ours, false), cur, "без нашей папки PATH не переписывается, пустые записи остаются");
    let on = path_with(&cur, ours, true);
    assert!(on.starts_with(&ours.to_string_lossy().to_string()));
    assert_eq!(path_with(&on, ours, true), on, "повторное включение ничего не меняет");
    assert_eq!(path_with(&on, ours, false), cur);
}

#[test]
fn release_reports_kind() {
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[]);
    assert_eq!(l.release(&env, "X").unwrap(), Released::NotOurs);
}

#[test]
fn relay_outage_releases_test_stores_without_accessing_windows_settings() {
    use airoute_core::apply::effective;
    use airoute_core::config::{Config, ProxyEntry};
    let d = tempfile::tempdir().unwrap();
    let l = ledger(d.path());
    let env = Env::with(&[("HTTPS_PROXY", "corporate")]);
    let (file, path) = claude(d.path());
    let config = Config {
        system_pac: true, env_vars: true, claude_code: true, relay_port: 18765,
        proxies: vec![ProxyEntry { id: "test".into(), name: "test".into(),
            proxy: airoute_core::proxy::parse_proxy("127.0.0.1:1080").unwrap() }],
        ..Config::default()
    };
    for ready in [false, true, false, true, false] {
        let e = effective(&config, ready);
        sync_env(&env, &l, e.env_vars, e.relay_port).unwrap();
        sync_claude(&file, &l, e.claude_code, e.relay_port).unwrap();
        if e.system_pac {
            l.apply(&env, "pac", "test-pac", false).unwrap();
        } else {
            l.release(&env, "pac").unwrap();
        }
        assert_eq!(env.get_v("pac").is_some(), ready);
        assert_eq!(env.get_v("HTTPS_PROXY").unwrap(), if ready {"http://127.0.0.1:18765"} else {"corporate"});
        assert_eq!(path.exists() && json(&path)["env"]["HTTPS_PROXY"].is_string(), ready);
    }
}
