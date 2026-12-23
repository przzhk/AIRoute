//! .env Codex и два файла настроек Antigravity. Всё во временных папках: настоящий профиль не трогается.

use airoute_core::dotenv::DotenvStore;
use airoute_core::integrations::{sync_antigravity_products, sync_codex_env, JsonFieldStore};
use airoute_core::owned::{Ledger, Store};
use std::path::Path;

const KEYS: [&str; 3] = ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"];
const PROXY: &str = "http://127.0.0.1:18765";

struct Home {
    dir: tempfile::TempDir,
    store: DotenvStore,
    ledger: Ledger,
}

fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".codex")).unwrap();
    let store = DotenvStore { path: dir.path().join(".codex").join(".env") };
    let ledger = Ledger::at(dir.path().join("owned.json"));
    Home { dir, store, ledger }
}

impl Home {
    fn on(&self, port: u16) -> Result<(), String> {
        sync_codex_env(&self.store, &self.ledger, true, port)
    }
    fn off(&self) -> Result<(), String> {
        sync_codex_env(&self.store, &self.ledger, false, 18765)
    }
    fn write(&self, body: impl AsRef<[u8]>) {
        std::fs::write(&self.store.path, body).unwrap();
    }
    fn read(&self) -> String {
        String::from_utf8(std::fs::read(&self.store.path).unwrap()).unwrap()
    }
    fn assert_applied(&self) {
        assert_eq!(self.store.get("HTTPS_PROXY").unwrap().as_deref(), Some(PROXY), "{}", self.read());
        assert_eq!(self.store.get("HTTP_PROXY").unwrap().as_deref(), Some(PROXY));
        assert_eq!(self.store.get("NO_PROXY").unwrap().as_deref(), Some("localhost,127.0.0.1,::1"));
    }
}

fn ours(nl: &str) -> String {
    format!("HTTPS_PROXY={PROXY} # AIRoute{nl}HTTP_PROXY={PROXY} # AIRoute{nl}NO_PROXY=localhost,127.0.0.1,::1 # AIRoute{nl}")
}

#[test]
fn created_file_has_no_bom_starts_with_a_comment_and_is_deleted_on_release() {
    let h = home();
    h.on(18765).unwrap();
    let s = h.read();
    let (first, rest) = s.split_once("\r\n").unwrap();
    assert!(first.starts_with("# AIRoute"), "{s:?}");
    assert_eq!(rest, ours("\r\n"));
    h.on(18765).unwrap(); // повтор ничего не меняет
    assert_eq!(h.read(), s);
    h.off().unwrap();
    assert!(!h.store.path.exists());
    assert_eq!(std::fs::read_dir(h.dir.path().join(".codex")).unwrap().count(), 0);
}

#[test]
fn a_file_the_user_added_to_is_kept() {
    let h = home();
    h.on(18765).unwrap();
    h.write(h.read() + "KEY=abc\r\n");
    h.off().unwrap();
    assert!(h.read().ends_with("\r\nKEY=abc\r\n") && !h.read().contains("PROXY"), "{:?}", h.read());
}

#[test]
fn missing_folder_is_not_created() {
    let dir = tempfile::tempdir().unwrap();
    let store = DotenvStore { path: dir.path().join(".codex").join(".env") };
    let ledger = Ledger::at(dir.path().join("owned.json"));
    sync_codex_env(&store, &ledger, true, 18765).unwrap();
    sync_codex_env(&store, &ledger, false, 18765).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn user_bytes_come_back_exactly() {
    for original in [
        "",
        "A=1",
        "A=1\n",
        "A=1\r\n",
        "A=1\n\nB=2",
        "# только комментарий\n",
        "\u{feff}",
        "\u{feff}# c\r\nK=v\r\n",
        "\u{feff}HTTPS_PROXY=http://old:1\n",
        "export HTTPS_PROXY=http://user:pw@host:1\r\nhttps_proxy='q'\r\n  Http_Proxy = z # c\r\nNO_PROXY=\r\n",
        "KEY=\"first\nHTTPS_PROXY=inside # AIRoute\nlast\"\nB=2\n",
        "KEY='one\r\ntwo'",
        "это не строка env\n=\n",
        "A=x\\",
        "A='x' # \"c",
    ] {
        let h = home();
        h.write(original);
        h.on(18765).unwrap();
        h.assert_applied();
        let on = h.read();
        assert!(on.starts_with(original), "{original:?} -> {on:?}");
        assert!(on.contains(&format!("HTTPS_PROXY={PROXY} # AIRoute")), "{on:?}");
        h.on(18765).unwrap();
        assert_eq!(h.read(), on, "{original:?}");
        h.off().unwrap();
        assert_eq!(h.read(), original, "{on:?}");
    }
}

#[test]
fn line_endings_and_final_newline_are_kept() {
    let h = home();
    h.write("A=1\n");
    h.on(18765).unwrap();
    assert_eq!(h.read(), format!("A=1\n{}", ours("\n")));
    h.off().unwrap();
    h.write("A=1\r\nB=2");
    h.on(18765).unwrap();
    assert_eq!(h.read(), format!("A=1\r\nB=2\r\n{}", ours("\r\n").trim_end()));
}

#[test]
fn a_bom_never_leaves_our_key_on_the_first_line() {
    let h = home();
    h.write("\u{feff}");
    h.on(18765).unwrap();
    assert_eq!(h.read(), format!("\u{feff}# AIRoute\r\n{}", ours("\r\n")));
    h.off().unwrap();
    assert_eq!(h.read(), "\u{feff}");
    // пользователь убрал всё над нашими строками
    h.write("\u{feff}X=1\n");
    h.on(18765).unwrap();
    h.write(h.read().replace("X=1\n", ""));
    h.on(18765).unwrap();
    assert!(h.read().starts_with("\u{feff}# AIRoute\n"), "{:?}", h.read());
    h.assert_applied();
    h.off().unwrap();
    assert_eq!(h.read(), "\u{feff}");
}

#[test]
fn a_line_below_ours_does_not_win_while_switched_on() {
    let h = home();
    h.write("A=1\n");
    h.on(18765).unwrap();
    h.write(h.read() + "export https_proxy=http://127.0.0.1:7890\n");
    h.on(18765).unwrap();
    h.assert_applied();
    assert!(h.read().ends_with(&format!("HTTPS_PROXY={PROXY} # AIRoute\n")), "{:?}", h.read());
    h.off().unwrap();
    assert_eq!(h.read(), "A=1\nexport https_proxy=http://127.0.0.1:7890\n");
}

#[test]
fn a_value_the_user_changed_in_our_line_stays_his() {
    let secret = "http://me:topsecret@10.0.0.1:8080";
    for reapplied in [false, true] {
        let h = home();
        h.write("A=1\n");
        h.on(18765).unwrap();
        h.write(h.read().replacen(PROXY, secret, 1));
        if reapplied {
            h.on(18765).unwrap();
            h.assert_applied();
            // в учёте нет чужого пароля
            let saved = h.ledger.original(&h.store, "HTTPS_PROXY").unwrap().flatten().unwrap();
            assert!(!saved.contains("topsecret"), "{saved}");
        }
        h.off().unwrap();
        assert!(h.read().starts_with(&format!("A=1\nHTTPS_PROXY={secret}")), "{:?}", h.read());
        assert!(!h.read().contains(PROXY) && !h.read().contains("NO_PROXY"), "{:?}", h.read());
    }
}

#[test]
fn a_deleted_line_or_file_is_not_brought_back_on_release() {
    let h = home();
    h.on(18765).unwrap();
    std::fs::remove_file(&h.store.path).unwrap();
    h.off().unwrap();
    assert!(!h.store.path.exists());
    assert!(KEYS.iter().all(|k| !h.ledger.has(&h.store, k).unwrap()));
}

#[test]
fn a_new_relay_port_rewrites_our_lines_in_place() {
    let h = home();
    h.write("A=1\n");
    h.on(18765).unwrap();
    h.write(h.read() + "B=2\n");
    h.on(18800).unwrap();
    assert_eq!(h.read(), format!("A=1\n{}B=2\n", ours("\n").replace("18765", "18800")));
    h.off().unwrap();
    assert_eq!(h.read(), "A=1\nB=2\n");
}

#[test]
fn broken_files_are_left_alone_and_errors_carry_no_contents() {
    for body in [&b"API_KEY=sk-secret\n\xff\xfe\n"[..], b"API_KEY=\"sk-secret\nHTTPS_PROXY=x\n"] {
        let h = home();
        h.write(body);
        let e = h.on(18765).unwrap_err();
        assert!(!e.contains("sk-secret") && e.contains(".env"), "{e}");
        assert_eq!(std::fs::read(&h.store.path).unwrap(), body);
        h.off().unwrap();
        assert_eq!(std::fs::read(&h.store.path).unwrap(), body);
    }
    // не читается: на месте файла папка
    let h = home();
    std::fs::create_dir(&h.store.path).unwrap();
    assert!(h.on(18765).is_err());
    assert!(h.store.path.is_dir());
}

#[test]
fn no_copy_of_the_file_lands_next_to_the_ledger() {
    let h = home();
    h.write("API_KEY=sk-secret\nHTTPS_PROXY=http://u:topsecret@h:1\n");
    h.on(18765).unwrap();
    let names = |p: &Path| std::fs::read_dir(p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    let mut top = names(h.dir.path());
    top.sort();
    assert_eq!(top, [".codex", "owned.json"]);
    assert_eq!(names(&h.dir.path().join(".codex")), [".env"]);
    let book = std::fs::read_to_string(h.ledger.path()).unwrap();
    assert!(!book.contains("sk-secret") && !book.contains("topsecret"), "{book}");
    assert_eq!(h.ledger.original(&h.store, "HTTPS_PROXY").unwrap(), Some(None));
}

// ---------- Antigravity: прежняя папка и папка редактора ----------

fn products(root: &Path) -> [JsonFieldStore; 2] {
    [("antigravity", "Antigravity"), ("antigravity_ide", "Antigravity IDE")].map(|(ns, dir)| JsonFieldStore {
        ns: ns.into(),
        path: root.join(dir).join("User").join("settings.json"),
        jsonc: true,
        parent: None,
        backup_dir: root.join("backups"),
    })
}

fn proxied(s: &JsonFieldStore) -> bool {
    std::fs::read_to_string(&s.path).is_ok_and(|t| t.contains("\"http.proxy\"") && t.contains("\"override\""))
}

#[test]
fn antigravity_is_either_folder() {
    let dir = tempfile::tempdir().unwrap();
    let (p, l) = (products(dir.path()), Ledger::at(dir.path().join("owned.json")));
    assert!(sync_antigravity_products(&p, &l, true, 18765).unwrap_err().contains("не найден"));
    sync_antigravity_products(&p, &l, false, 18765).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    for only in [0, 1] {
        let dir = tempfile::tempdir().unwrap();
        let (p, l) = (products(dir.path()), Ledger::at(dir.path().join("owned.json")));
        std::fs::create_dir(p[only].path.parent().unwrap().parent().unwrap()).unwrap();
        sync_antigravity_products(&p, &l, true, 18765).unwrap();
        assert!(proxied(&p[only]));
        assert!(!p[1 - only].path.parent().unwrap().parent().unwrap().exists());
        sync_antigravity_products(&p, &l, false, 18765).unwrap();
        assert!(!proxied(&p[only]));
    }
}

/// Обновление с 2.3.0: настройка включена и записана в прежний файл, редактор читает новый.
#[test]
fn antigravity_update_adds_the_new_file_and_releases_both() {
    let dir = tempfile::tempdir().unwrap();
    let (p, l) = (products(dir.path()), Ledger::at(dir.path().join("owned.json")));
    for s in &p {
        std::fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        std::fs::write(&s.path, "{\n  \"editor.fontSize\": 14\n}\n").unwrap();
    }
    sync_antigravity_products(&p[..1], &l, true, 18765).unwrap();
    assert!(!proxied(&p[1]));
    sync_antigravity_products(&p, &l, true, 18765).unwrap();
    assert!(proxied(&p[0]) && proxied(&p[1]));
    sync_antigravity_products(&p, &l, false, 18765).unwrap();
    for s in &p {
        assert_eq!(std::fs::read_to_string(&s.path).unwrap(), "{\n  \"editor.fontSize\": 14\n}\n");
    }
}

#[test]
fn antigravity_failure_in_one_folder_does_not_stop_the_other() {
    for broken in [0, 1] {
        let dir = tempfile::tempdir().unwrap();
        let (p, l) = (products(dir.path()), Ledger::at(dir.path().join("owned.json")));
        for s in &p {
            std::fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        }
        std::fs::write(&p[broken].path, "не json").unwrap();
        assert!(sync_antigravity_products(&p, &l, true, 18765).is_err());
        assert!(proxied(&p[1 - broken]));
        assert_eq!(std::fs::read_to_string(&p[broken].path).unwrap(), "не json");
        let _ = sync_antigravity_products(&p, &l, false, 18765);
        assert!(!proxied(&p[1 - broken]));
    }
}
