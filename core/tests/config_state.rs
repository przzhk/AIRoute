//! Целостность конфигурации (P2-04, P3-02), экспорт и импорт (P2-01, P2-03),
//! включение интеграций только при готовом релее (P1-03).
//! Отдельный процесс: каталог настроек — временный (AIROUTE_HOME).

use airoute_core::apply::effective;
#[cfg(not(windows))]
use airoute_core::apply::apply_all;
use airoute_core::config::{config_path, Config, ProxyEntry};
use airoute_core::proxy::parse_proxy;
use airoute_core::relay::switch_target;
use std::sync::{Arc, Barrier, Once};

static INIT: Once = Once::new();
static mut DIR: Option<tempfile::TempDir> = None;
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn home() -> std::sync::MutexGuard<'static, ()> {
    INIT.call_once(|| {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("AIROUTE_HOME", d.path().join("app"));
        std::env::set_var("USERPROFILE", d.path().join("user"));
        std::env::set_var("HOME", d.path().join("user"));
        std::env::set_var("APPDATA", d.path().join("appdata"));
        #[allow(static_mut_refs)]
        unsafe {
            DIR = Some(d)
        };
    });
    let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // сам config.json, его копия и отложенные испорченные файлы прошлого теста
    let _ = std::fs::remove_dir_all(config_path().parent().unwrap());
    g
}

fn entry(id: &str, raw: &str) -> ProxyEntry {
    ProxyEntry { id: id.into(), name: id.into(), proxy: parse_proxy(raw).unwrap() }
}

const UUID: &str = "11112222-3333-4444-5555-666677778888";

fn sample() -> Config {
    Config {
        proxies: vec![
            entry("aaaaaaaaaaaa", "http://bob:S3CRET-HTTP-PW-1@10.0.0.1:8080"),
            entry("bbbbbbbbbbbb", "socks5://alice:SOCKS-PW-UNIQUE@10.0.0.2:1080"),
            entry("cccccccccccc", &format!("vless://{UUID}@10.0.0.3:443?security=reality&pbk=PUBKEY-012345678901234567890123456789012345&sni=x.com#nl")),
        ],
        active: "bbbbbbbbbbbb".into(),
        token: "TOKEN-ABCDEF".into(),
        relay_port: 18765,
        ..Default::default()
    }
}

// ---------- P2-04: гонки ----------

#[test]
fn lost_update_without_lock_and_none_with_update() {
    let _g = home();
    Config::default().save().unwrap();
    // старый способ: два снимка, сохранённые по очереди, теряют правку
    let mut a = Config::load().unwrap();
    let mut b = Config::load().unwrap();
    a.proxies.push(entry("aaaaaaaaaaaa", "1.1.1.1:80"));
    b.active = "x".into();
    a.save().unwrap();
    b.save().unwrap();
    assert!(Config::load().unwrap().proxies.is_empty(), "проблема воспроизводится на прямом load/save");
    // новый способ
    Config::default().save().unwrap();
    Config::update(|c| {
        c.proxies.push(entry("aaaaaaaaaaaa", "1.1.1.1:80"));
        Ok(())
    })
    .unwrap();
    Config::update(|c| {
        c.failover = false;
        Ok(())
    })
    .unwrap();
    let c = Config::load().unwrap();
    assert_eq!(c.proxies.len(), 1);
    assert!(!c.failover);
}

#[test]
fn failover_does_not_override_manual_choice_or_revive_deleted() {
    let _g = home();
    sample().save().unwrap();
    // ручной выбор после начала фоновой операции
    Config::update(|c| {
        c.active = "aaaaaaaaaaaa".into();
        Ok(())
    })
    .unwrap();
    let (c, switched) = Config::update(|c| Ok(switch_target(c, "bbbbbbbbbbbb", "cccccccccccc"))).unwrap();
    assert!(!switched);
    assert_eq!(c.active, "aaaaaaaaaaaa");
    // удалённый прокси не возвращается
    Config::update(|c| {
        c.proxies.retain(|e| e.id != "cccccccccccc");
        Ok(())
    })
    .unwrap();
    let (c, switched) = Config::update(|c| Ok(switch_target(c, "aaaaaaaaaaaa", "cccccccccccc"))).unwrap();
    assert!(!switched);
    assert_eq!(c.proxies.len(), 2);
    // обычное переключение работает
    let (c, switched) = Config::update(|c| Ok(switch_target(c, "aaaaaaaaaaaa", "bbbbbbbbbbbb"))).unwrap();
    assert!(switched && c.active == "bbbbbbbbbbbb");
}

#[test]
fn parallel_updates_stress() {
    let _g = home();
    Config::default().save().unwrap();
    let n = 8;
    let per = 25;
    let bar = Arc::new(Barrier::new(n + 1));
    let mut hs = vec![];
    for t in 0..n {
        let bar = bar.clone();
        hs.push(std::thread::spawn(move || {
            bar.wait();
            for i in 0..per {
                Config::update(|c| {
                    c.proxies.push(entry(&format!("{t:02x}{i:010x}"), &format!("10.0.{t}.{i}:80")));
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    // одновременно «фоновое переключение» и правка флагов
    let bar2 = bar.clone();
    let sw = std::thread::spawn(move || {
        bar2.wait();
        for i in 0..100 {
            Config::update(|c| {
                if let Some(first) = c.proxies.first().map(|e| e.id.clone()) {
                    let was = c.active_proxy().map(|e| e.id.clone()).unwrap_or_default();
                    switch_target(c, &was, &first);
                }
                c.notify = i % 2 == 0;
                Ok(())
            })
            .unwrap();
        }
    });
    for h in hs {
        h.join().unwrap();
    }
    sw.join().unwrap();
    let c = Config::load().unwrap();
    assert_eq!(c.proxies.len(), n * per, "ни один прокси не потерян");
    assert!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(config_path()).unwrap()).is_ok());
}

#[test]
fn update_writes_once_and_skips_unchanged() {
    let _g = home();
    let mut c0 = Config::default();
    c0.ensure_token();
    c0.save().unwrap();
    let before = std::fs::metadata(config_path()).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    Config::update(|_| Ok(())).unwrap();
    assert_eq!(std::fs::metadata(config_path()).unwrap().modified().unwrap(), before, "неизменённая конфигурация не перезаписывается");
    // ошибка внутри изменения — файл не трогается
    let e = Config::update(|c| {
        c.failover = false;
        Err::<(), _>("отказ".to_string())
    });
    assert!(e.is_err());
    assert!(Config::load().unwrap().failover);
}

#[test]
fn update_reports_save_error() {
    let _g = home();
    Config::default().save().unwrap();
    // на месте config.json — каталог: сохранить невозможно
    let p = config_path();
    std::fs::remove_file(&p).unwrap();
    std::fs::create_dir_all(p.join("x")).unwrap();
    let r = Config::update(|c| {
        c.failover = false;
        Ok(())
    });
    assert!(r.is_err());
    std::fs::remove_dir_all(&p).unwrap();
}

// ---------- P2-01: экспорт ----------

#[test]
fn export_without_secrets_has_no_secrets() {
    let _g = home();
    let c = sample();
    let text = serde_json::to_string(&c.export_json(false)).unwrap();
    for secret in ["S3CRET-HTTP-PW-1", "SOCKS-PW-UNIQUE", UUID, "vless://", "PUBKEY", "TOKEN-ABCDEF", "token", "relay_port"] {
        assert!(!text.contains(secret), "в экспорте без паролей нашлось {secret}: {text}");
    }
    assert!(text.contains("10.0.0.3") && text.contains("\"bob\""), "адреса и логины остаются: {text}");
    // рабочая конфигурация не изменилась
    assert_eq!(c.proxies[0].proxy.pass, "S3CRET-HTTP-PW-1");
    assert!(!c.proxies[2].proxy.user.is_empty());
}

#[test]
fn export_with_secrets_round_trip() {
    let _g = home();
    let c = sample();
    let v = c.export_json(true);
    let text = serde_json::to_string(&v).unwrap();
    assert!(text.contains("S3CRET-HTTP-PW-1") && text.contains(UUID) && !text.contains("TOKEN-ABCDEF"));
    let inc = Config::parse_import(text.as_bytes()).unwrap();
    let (m, incomplete) = Config::default().merge_import(inc);
    assert_eq!(incomplete, 0);
    assert_eq!(m.proxies.len(), 3);
    let active = m.proxies.iter().find(|e| e.id == m.active).unwrap();
    assert_eq!(active.name, "bbbbbbbbbbbb", "активным остаётся второй");
    assert!(m.proxies.iter().all(|e| !["aaaaaaaaaaaa", "bbbbbbbbbbbb", "cccccccccccc"].contains(&e.id.as_str())), "новые id");
}

/// Ключ proxycheck.io хранится как пароли: в файле защищён, в экспорт без паролей не попадает.
#[test]
fn the_proxycheck_key_is_kept_like_a_password() {
    let _g = home();
    let mut c = sample();
    c.proxycheck_key = "KEY-1111-2222".into();
    c.save().unwrap();
    let disk = std::fs::read_to_string(config_path()).unwrap();
    assert!(disk.contains("proxycheck_key"));
    #[cfg(windows)]
    assert!(!disk.contains("KEY-1111-2222"), "{disk}");
    assert_eq!(Config::load().unwrap().proxycheck_key, "KEY-1111-2222");
    assert!(!serde_json::to_string(&c.export_json(false)).unwrap().contains("KEY-1111"));
    assert!(serde_json::to_string(&c.export_json(true)).unwrap().contains("KEY-1111-2222"));
    // файл без ключа его не стирает
    let without = Config::parse_import(serde_json::to_string(&c.export_json(false)).unwrap().as_bytes()).unwrap();
    assert_eq!(c.merge_import(without).0.proxycheck_key, "KEY-1111-2222");
}

// ---------- P2-03: импорт ----------

#[test]
fn import_into_non_empty_profile_maps_active_and_dedups() {
    let _g = home();
    let mut cur = Config { proxies: vec![entry("dddddddddddd", "socks5://alice:SOCKS-PW-UNIQUE@10.0.0.2:1080"), entry("eeeeeeeeeeee", "9.9.9.9:80")], active: "eeeeeeeeeeee".into(), token: "keep".into(), relay_port: 18800, ..Default::default() };
    let inc = Config::parse_import(serde_json::to_string(&sample().export_json(true)).unwrap().as_bytes()).unwrap();
    let (m, _) = cur.merge_import(inc.clone());
    assert_eq!(m.proxies.len(), 4, "дубликат SOCKS не добавлен");
    assert_eq!(m.active, "dddddddddddd", "активный — существующий дубликат с его актуальным id");
    assert_eq!(m.token, "keep");
    assert_eq!(m.relay_port, 18800);
    // повторный импорт — без лишних дублей
    cur = m;
    let (m2, _) = cur.merge_import(inc);
    assert_eq!(m2.proxies.len(), 4);
}

#[test]
fn import_sanitized_file_reports_missing_secrets_and_keeps_existing() {
    let _g = home();
    let inc = Config::parse_import(serde_json::to_string(&sample().export_json(false)).unwrap().as_bytes()).unwrap();
    let (m, incomplete) = Config::default().merge_import(inc.clone());
    assert_eq!(incomplete, 3, "HTTP и SOCKS без пароля, VLESS без ссылки");
    // в профиле с полными данными секреты не теряются
    let (m2, incomplete2) = sample().merge_import(inc);
    assert_eq!(incomplete2, 0);
    assert_eq!(m2.proxies.len(), 3);
    assert_eq!(m2.proxies[0].proxy.pass, "S3CRET-HTTP-PW-1");
    let _ = m;
}

#[test]
fn import_different_protocols_same_host_port() {
    let _g = home();
    let cur = Config { proxies: vec![entry("aaaaaaaaaaaa", "http://10.0.0.9:1080")], active: "aaaaaaaaaaaa".into(), ..Default::default() };
    let inc = Config { proxies: vec![entry("x1", "socks5://10.0.0.9:1080")], active: "x1".into(), ..Default::default() };
    let (m, _) = cur.merge_import(inc);
    assert_eq!(m.proxies.len(), 2);
    assert_eq!(m.proxies.iter().find(|e| e.id == m.active).unwrap().proxy.scheme, "socks5");
}

#[test]
fn import_bad_active_and_bad_json() {
    let _g = home();
    let cur = Config { proxies: vec![entry("aaaaaaaaaaaa", "1.1.1.1:80")], active: "aaaaaaaaaaaa".into(), ..Default::default() };
    let inc = Config { proxies: vec![entry("x1", "2.2.2.2:80")], active: "nope".into(), ..Default::default() };
    let (m, _) = cur.merge_import(inc);
    assert_eq!(m.active, "aaaaaaaaaaaa", "неизвестный active — остаётся текущий");
    assert!(Config::parse_import(b"{broken").is_err());
    assert!(Config::parse_import(b"[1,2]").is_err());
    // старый формат: просто config.json
    let old = serde_json::to_vec(&sample()).unwrap();
    assert_eq!(Config::parse_import(&old).unwrap().proxies.len(), 3);
}

// ---------- P1-03: интеграции только при готовом релее ----------

// apply_all вызывает WinINet и HKCU даже с временным USERPROFILE.
// Полный прогон с in-memory платформой доступен вне Windows.
#[cfg(not(windows))]
#[test]
fn e_relay_not_ready_changes_nothing() {
    let _g = home();
    let user = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let cp = user.join(".claude").join("settings.json");
    std::fs::create_dir_all(cp.parent().unwrap()).unwrap();
    std::fs::write(&cp, r#"{"env":{"HTTPS_PROXY":"http://127.0.0.1:7890"}}"#).unwrap();
    let mut c = sample();
    c.env_vars = true;
    c.system_pac = true;
    assert!(!effective(&c, false).any_feature());
    let msgs = apply_all(&c, false);
    assert!(msgs.iter().any(|m| m.contains("релей")), "{msgs:?}");
    assert_eq!(std::fs::read_to_string(&cp).unwrap(), r#"{"env":{"HTTPS_PROXY":"http://127.0.0.1:7890"}}"#);
    assert!(!airoute_core::platform::pac_active(18765));
    assert_eq!(airoute_core::platform::get_user_env_opt("HTTPS_PROXY").unwrap(), None);
    // релей готов — применяется, потом релей упал — всё снимается
    let msgs = apply_all(&c, true);
    assert!(msgs.is_empty(), "{msgs:?}");
    assert!(airoute_core::platform::pac_active(18765));
    assert!(std::fs::read_to_string(&cp).unwrap().contains("18765"));
    apply_all(&c, false);
    assert!(!airoute_core::platform::pac_active(18765));
    assert_eq!(airoute_core::platform::get_user_env_opt("HTTPS_PROXY").unwrap(), None);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&cp).unwrap()).unwrap();
    assert_eq!(v["env"]["HTTPS_PROXY"], "http://127.0.0.1:7890");
}

#[test]
fn no_proxies_means_no_integrations() {
    let _g = home();
    let c = Config { system_pac: true, env_vars: true, ..Default::default() };
    assert!(!effective(&c, true).any_feature());
}

#[test]
fn sanitized_profiles_sharing_endpoint_keep_identity_and_selection() {
    let mut c = sample();
    let mut second = c.proxies[2].clone();
    second.id = "eeeeeeeeeeee".into();
    second.proxy.user = "11111111-2222-3333-4444-555555555555".into();
    second.proxy.pass = second.proxy.pass.replace(UUID, &second.proxy.user);
    c.active = second.id.clone();
    c.proxies.push(second);
    let sanitized = Config::parse_import(&serde_json::to_vec(&c.export_json(false)).unwrap()).unwrap();
    let (restored, missing) = Config::default().merge_import(sanitized.clone());
    assert_eq!(missing, 4);
    assert_eq!(restored.proxies.len(), 4);
    assert_eq!(restored.active, restored.proxies[3].id);
    let (again, _) = restored.merge_import(sanitized.clone());
    assert_eq!(again.proxies, restored.proxies);
    assert_eq!(again.active, restored.active);
    let (completed, missing) = again.merge_import(c.clone());
    assert_eq!(missing, 0);
    assert_eq!(completed.proxies.len(), 4);
    assert_eq!(completed.active_proxy().unwrap().proxy, c.proxies[3].proxy);
    c.proxies.swap(2, 3);
    let (same, _) = c.merge_import(sanitized);
    assert_eq!(same.active, c.active);
    assert_eq!(same.proxies, c.proxies);
}

fn write_config(bytes: &[u8]) {
    std::fs::create_dir_all(config_path().parent().unwrap()).unwrap();
    std::fs::write(config_path(), bytes).unwrap();
}

/// Отложенные испорченные файлы настроек.
fn set_aside() -> Vec<Vec<u8>> {
    let dir = std::fs::read_dir(config_path().parent().unwrap()).unwrap();
    dir.map(|f| f.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("config.broken-"))
        .map(|p| std::fs::read(p).unwrap())
        .collect()
}

#[cfg(windows)]
#[test]
fn an_undecryptable_secret_marks_only_its_proxy() {
    let _g = home();
    let mut cfg = sample();
    cfg.proxies[0].proxy.pass = "dpapi:invalid!".into();
    cfg.proxies[2].proxy.user = "dpapi:invalid!".into();
    let bytes = serde_json::to_vec(&cfg).unwrap();
    write_config(&bytes);
    let c = Config::load().unwrap();
    assert_eq!(c.proxies.iter().map(|e| e.proxy.incomplete()).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(c.proxies[1].proxy.pass, "SOCKS-PW-UNIQUE");
    // при запуске об этом говорят, а прежний файл с зашифрованным остаётся
    let said = Config::recover().unwrap().expect("человеку есть что сказать");
    assert!(said.contains("config.broken-"), "{said}");
    Config::update(|c| { c.failover = false; Ok(()) }).unwrap();
    assert_eq!(set_aside(), [bytes]);
}

#[test]
fn a_broken_config_is_set_aside_and_the_last_good_copy_takes_its_place() {
    let _g = home();
    sample().save().unwrap();
    let good = Config::load().unwrap();
    write_config(b"{broken");
    assert!(Config::load().is_err());
    let said = Config::recover().unwrap().expect("человеку есть что сказать");
    assert!(said.contains("из последней удачной копии"), "{said}");
    assert_eq!(Config::load().unwrap(), good);
    assert_eq!(set_aside(), [b"{broken".to_vec()]);
    assert_eq!(Config::recover(), Ok(None), "повторный запуск уже в порядке");
}

#[test]
fn a_broken_config_without_a_good_copy_starts_anew() {
    let _g = home();
    write_config(b"{broken");
    let said = Config::recover().unwrap().expect("человеку есть что сказать");
    assert!(said.contains("начаты заново"), "{said}");
    Config::update(|c| { c.failover = false; Ok(()) }).unwrap();
    assert!(!Config::load().unwrap().failover);
    assert_eq!(set_aside(), [b"{broken".to_vec()]);
}

#[test]
fn a_byte_order_mark_is_not_damage() {
    let _g = home();
    write_config("\u{feff}{\"failover\": false}".as_bytes());
    assert_eq!(Config::recover(), Ok(None));
    assert!(!Config::load().unwrap().failover);
}

/// Файл, который не читается (здесь на его месте папка), — не порча: его не трогают.
#[test]
fn an_unreadable_config_is_left_alone() {
    let _g = home();
    std::fs::create_dir_all(config_path()).unwrap();
    assert!(Config::recover().unwrap_err().contains("не удалось прочитать"));
    assert!(config_path().is_dir() && set_aside().is_empty());
}

#[cfg(windows)]
#[test]
fn secrets_of_link_proxies_are_not_stored_in_clear() {
    let _g = home();
    let mut c = sample();
    c.proxies.push(entry("dddddddddddd", "hysteria2://HY2-AUTH-SECRET@10.0.0.4:443?sni=x.com#de"));
    c.save().unwrap();
    let text = std::fs::read_to_string(config_path()).unwrap();
    for secret in [UUID, "HY2-AUTH-SECRET", "S3CRET-HTTP-PW-1", "SOCKS-PW-UNIQUE"] {
        assert!(!text.contains(secret), "{secret} лежит открыто: {text}");
    }
    // логин обычного прокси — не секрет
    assert!(text.contains("\"bob\""));
    assert_eq!(Config::load().unwrap().proxies, c.proxies);
    // прежние файлы с открытым UUID читаются и переписываются при следующем сохранении
    write_config(&serde_json::to_vec(&c).unwrap());
    assert_eq!(Config::load().unwrap().proxies, c.proxies);
    Config::update(|c| { c.failover = false; Ok(()) }).unwrap();
    assert!(!std::fs::read_to_string(config_path()).unwrap().contains(UUID));
}

#[cfg(windows)]
#[test]
fn importing_a_copy_of_config_json_keeps_the_passwords() {
    let _g = home();
    let mut c = sample();
    c.proxycheck_key = "PROXYCHECK-KEY".into();
    c.save().unwrap();
    let imported = Config::parse_import(&std::fs::read(config_path()).unwrap()).unwrap();
    assert_eq!(imported.proxies, c.proxies);
    assert_eq!(imported.proxycheck_key, "PROXYCHECK-KEY");
}

#[test]
fn master_switch_pauses_all_and_restores_exact_choices_after_restart() {
    let mut c = sample();
    c.power(true);
    assert!(c.system_pac && c.codex_cli() && c.claude_code());
    c.env_vars = true;
    c.antigravity = true;
    let expected = c.clone();
    c.power(false);
    c.power(false);
    assert!(!c.any_feature() && !c.codex_cli() && !c.claude_code());
    let mut restored: Config = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    restored.power(true);
    assert_eq!(expected, restored);
}

/// Мастер первой настройки показывается один раз: отметка хранится в config.json
/// и не сбрасывается при загрузке настроек из файла старой версии.
#[test]
fn setup_done_is_persisted_and_survives_import() {
    let _g = home();
    assert!(!Config::load().unwrap().setup_done);
    Config::update(|c| {
        c.setup_done = true;
        Ok(())
    })
    .unwrap();
    let saved = Config::load().unwrap();
    assert!(saved.setup_done);
    let old = Config::parse_import(br#"{"airoute":2,"secrets":false,"config":{"theme":"dark"}}"#).unwrap();
    assert!(!old.setup_done);
    assert!(saved.merge_import(old).0.setup_done);
}

// ---------- перенос набора «Gemini» ----------

/// Старый выбор: набор «Gemini» включён или нет, группа antigravity включена или нет.
fn old_gemini(preset: bool, group: bool) -> String {
    format!(r#"{{"theme":"dark","groups":{{"claude":true,"antigravity":{group}}},"presets":{{"gemini":{preset},"cursor":true}},"extra_domains":["a.com","https://AI.Studio/x","gemini.google.com"],"token":"t"}}"#)
}

#[test]
fn removed_gemini_preset_is_migrated_the_same_way_on_load_and_import() {
    let _g = home();
    let kept = ["a.com", "https://AI.Studio/x", "gemini.google.com"];
    let moved = ["a.com", "https://AI.Studio/x", "gemini.google.com", "aistudio.google.com", "makersuite.google.com", "alkalimakersuite-pa.clients6.google.com"];
    for (preset, group, want) in [(true, false, &moved[..]), (true, true, &kept[..]), (false, false, &kept[..]), (false, true, &kept[..])] {
        let file = old_gemini(preset, group);
        std::fs::write(config_path(), &file).unwrap();
        for c in [Config::load().unwrap(), Config::parse_import(file.as_bytes()).unwrap()] {
            assert_eq!(c.extra_domains, want, "набор {preset}, группа {group}");
            assert_eq!(c.presets.keys().collect::<Vec<_>>(), ["cursor"]);
            // остальное не тронуто
            assert_eq!((c.theme.as_str(), c.token.as_str(), c.groups["claude"], c.groups["antigravity"]), ("dark", "t", true, group));
            assert!(c.domains().contains(&"gemini.google.com".to_string()));
        }
        // перенос сам по себе файл не переписывает, а повторный ничего не меняет
        Config::update(|_| Ok(())).unwrap();
        assert_eq!(std::fs::read_to_string(config_path()).unwrap(), file);
        let (saved, _) = Config::update(|c| {
            c.notify = false;
            Ok(())
        })
        .unwrap();
        assert!(!std::fs::read_to_string(config_path()).unwrap().contains("\"gemini\":"));
        assert_eq!(Config::load().unwrap(), saved);
        assert_eq!(saved.extra_domains, want);
    }
}

#[test]
fn migration_leaves_a_fresh_config_as_it_is() {
    let _g = home();
    Config::default().save().unwrap();
    assert_eq!(Config::load().unwrap(), Config::default());
    // без списка групп все включены, и переносить адреса незачем
    let empty = br#"{"groups":{},"presets":{"gemini":true}}"#;
    std::fs::write(config_path(), empty).unwrap();
    for c in [Config::load().unwrap(), Config::parse_import(empty).unwrap()] {
        assert!(c.extra_domains.is_empty() && c.presets.is_empty());
    }
}

/// Было: после обновления с 2.7.0 UUID и пароль Hysteria2 лежали открыто, пока человек не изменит какую-нибудь настройку.
#[cfg(windows)]
#[test]
fn an_upgraded_config_does_not_keep_the_uuid_in_clear() {
    let _g = home();
    write_config(&serde_json::to_vec(&sample()).unwrap());
    assert_eq!(Config::recover(), Ok(None));
    for file in [config_path(), config_path().with_extension("json.bak")] {
        assert!(!std::fs::read_to_string(&file).unwrap().contains(UUID), "{}", file.display());
    }
    assert_eq!(Config::load().unwrap().proxies, sample().proxies);
}

/// Было: копия, занятая на миг антивирусом, считалась отсутствующей, и прокси пропадали.
#[cfg(windows)]
#[test]
fn a_locked_good_copy_is_not_taken_for_none() {
    use std::os::windows::fs::OpenOptionsExt;
    let _g = home();
    sample().save().unwrap();
    write_config(b"");
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(config_path().with_extension("json.bak")).unwrap();
    assert!(Config::recover().unwrap_err().contains("не удалось прочитать"));
    assert!(config_path().exists());
    drop(held);
    assert!(Config::recover().unwrap().unwrap().contains("из последней удачной копии"));
}
