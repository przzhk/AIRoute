//! Claude Code, Antigravity и .env Codex: прописываем им адрес релея. Здесь же уборка обёртки codex.cmd от версий до 2.5
//! и остатков после потерянного учёта.

use crate::config::{app_dir, home_dir, relay_url, NO_PROXY_LIST};
use crate::dotenv::DotenvStore;
use crate::owned::{write_foreign, Ledger, Store};
use crate::platform;
use crate::tools::{self, Tool};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Убирает комментарии и висячие запятые (settings.json у VS Code и Antigravity — JSONC).
pub fn strip_jsonc(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let (mut in_str, mut esc, mut i) = (false, false, 0);
    while i < b.len() {
        let c = b[i];
        if in_str {
            out.push(c);
            if esc {
                esc = false
            } else if c == b'\\' {
                esc = true
            } else if c == b'"' {
                in_str = false
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_str = true;
            out.push(c);
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        } else {
            out.push(c);
        }
        i += 1;
    }
    // висячие запятые
    let mut res = Vec::with_capacity(out.len());
    let mut in_str = false;
    let mut esc = false;
    for (k, &c) in out.iter().enumerate() {
        if in_str {
            if esc { esc = false } else if c == b'\\' { esc = true } else if c == b'"' { in_str = false }
            res.push(c);
            continue;
        }
        if c == b'"' {
            in_str = true;
        }
        if c == b',' {
            let rest = out[k + 1..].iter().find(|x| !x.is_ascii_whitespace());
            if matches!(rest, Some(b'}') | Some(b']')) {
                continue;
            }
        }
        res.push(c);
    }
    String::from_utf8_lossy(&res).into_owned()
}

/// Содержимое файла; пусто, если его нет.
fn read_text(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        other => other.map_err(|e| e.to_string()),
    }
}

fn is_blank(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').trim().is_empty()
}

fn parse_obj(path: &Path, text: &str, jsonc: bool) -> Result<Map<String, Value>, String> {
    let s = text.trim_start_matches('\u{feff}');
    if s.trim().is_empty() {
        return Ok(Map::new());
    }
    let s = if jsonc { strip_jsonc(s) } else { s.to_string() };
    match serde_json::from_str::<Value>(&s) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(format!("В {} не объект JSON — поправьте файл вручную.", path.display())),
        Err(e) => Err(format!("{} повреждён и не читается — поправьте его или удалите: {e}", path.display())),
    }
}

/// Есть ли в файле уже ровно эти байты: тогда переписывать его незачем.
fn holds(path: &Path, body: &[u8]) -> bool {
    std::fs::read(path).is_ok_and(|old| old == body)
}

fn pretty(m: &Map<String, Value>) -> Result<String, String> {
    Ok(serde_json::to_string_pretty(m).map_err(|e| e.to_string())? + "\n")
}

/// Остались одни скобки: ни полей, ни комментариев.
fn nothing_left(body: &str) -> bool {
    body.trim_start_matches('\u{feff}').split_whitespace().collect::<String>() == "{}"
}

/// Одно поле в JSON-файле настроек (на верхнем уровне или внутри объекта `parent`).
/// Значения в учёте хранятся как текст JSON, чтобы вернуть и строку, и число, и объект как было.
pub struct JsonFieldStore {
    pub ns: String,
    pub path: PathBuf,
    pub jsonc: bool,
    pub parent: Option<String>,
    pub backup_dir: PathBuf,
}

/// Пустой объект без переносов внутри; метка UTF-8 и конец строки остаются.
fn collapsed(body: &str) -> String {
    match (body.find('{'), body.rfind('}')) {
        (Some(open), Some(close)) => format!("{}{{}}{}", &body[..open], &body[close + 1..]),
        _ => body.to_string(),
    }
}

/// Так кончались имена копий чужих настроек у прежних версий.
const OLD_COPY: &str = ".before-airoute";

/// Копию прежней версии заменяет метка, если файл тогда был пустым объектом.
fn drop_copy(copy: &Path, marker: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read(copy) else { return Ok(()) };
    if nothing_left(&String::from_utf8_lossy(&text)) {
        crate::owned::write_atomic(marker, b"")?;
    }
    std::fs::remove_file(copy).map_err(|e| format!("не удалось удалить {}: {e}", copy.display()))
}

/// Убирает копии прежних версий и у тех настроек, которых AIRoute больше не касается: в них бывают ключи API.
pub fn drop_old_copies(backups: &Path) {
    for file in std::fs::read_dir(backups).into_iter().flatten().flatten() {
        let copy = file.path();
        if let Some(name) = file.file_name().to_string_lossy().strip_suffix(OLD_COPY) {
            // не вышло — повторится при следующем запуске
            let _ = drop_copy(&copy, &backups.join(format!("{name}.was-empty")));
        }
    }
}

/// Есть ли сейчас диск или сетевая папка, где лежит `folder`.
fn reachable(folder: &Path) -> bool {
    folder.ancestors().filter(|p| !p.as_os_str().is_empty()).last().is_none_or(Path::exists)
}

impl JsonFieldStore {
    /// Метка «файл был пустым объектом и до AIRoute»: тогда его и вернуть таким, а не удалить. Копий чужих
    /// настроек не держим (в них бывают ключи API), а копии прежних версий убираем.
    fn empty_marker(&self) -> Result<PathBuf, String> {
        // Claude Code — без приставки: его копии прежних версий лежат так
        let prefix = match self.ns.as_str() {
            "claude" => String::new(),
            ns if ns.starts_with("claude@") => "moved-".into(),
            ns => format!("{ns}-"),
        };
        let name = format!("{prefix}{}", self.path.file_name().unwrap_or_default().to_string_lossy());
        let marker = self.backup_dir.join(format!("{name}.was-empty"));
        drop_copy(&self.backup_dir.join(format!("{name}{OLD_COPY}")), &marker)?;
        Ok(marker)
    }

    /// Текст с изменённым полем и прежними комментариями и оформлением. m — каким должен стать объект.
    fn edited(&self, text: &str, key: &str, v: Option<&str>, m: &Map<String, Value>) -> Result<String, String> {
        let new = match &self.parent {
            Some(p) => crate::jsonc::set_nested(text, p, key, v, m.contains_key(p)),
            None => crate::jsonc::set_field(text, key, v),
        };
        let new = new.filter(|new| parse_obj(&self.path, new, self.jsonc).as_ref() == Ok(m));
        new.ok_or_else(|| format!("не удалось изменить {key} в {} — поправьте файл вручную", self.path.display()))
    }
}

impl Store for JsonFieldStore {
    fn ns(&self) -> String {
        self.ns.clone()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let m = parse_obj(&self.path, &read_text(&self.path)?, self.jsonc)?;
        let obj = match &self.parent {
            Some(p) => match m.get(p) {
                Some(Value::Object(o)) => o.clone(),
                _ => return Ok(None),
            },
            None => m,
        };
        Ok(obj.get(key).map(|v| v.to_string()))
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        let text = read_text(&self.path)?;
        let mut m = parse_obj(&self.path, &text, self.jsonc)?;
        let val = match v {
            Some(t) => Some(serde_json::from_str::<Value>(t).map_err(|e| format!("неверное значение для {key}: {e}"))?),
            None => None,
        };
        let marker = self.empty_marker()?;
        let hollow = marker.with_extension("empty-parent");
        let mut returned = false;
        match &self.parent {
            Some(p) => {
                if v.is_some() {
                    // пустой объект человека надо вернуть пустым, а не убрать
                    match m.get(p) {
                        Some(Value::Object(o)) if o.is_empty() => crate::owned::write_atomic(&hollow, b"")?,
                        None => drop(std::fs::remove_file(&hollow)),
                        _ => {}
                    }
                }
                let mut o = match m.get(p) {
                    Some(Value::Object(o)) => o.clone(),
                    Some(_) => return Err(format!("в {} поле {p} не объект — поправьте файл вручную", self.path.display())),
                    None => Map::new(),
                };
                // shift_remove: порядок остальных ключей пользователя не меняется
                match val {
                    Some(x) => o.insert(key.into(), x),
                    None => o.shift_remove(key),
                };
                returned = o.is_empty() && hollow.exists();
                if o.is_empty() && !returned {
                    m.shift_remove(p);
                } else {
                    m.insert(p.clone(), Value::Object(o));
                }
            }
            None => {
                match val {
                    Some(x) => m.insert(key.into(), x),
                    None => m.shift_remove(key),
                };
            }
        }
        if v.is_some() {
            if !self.path.exists() {
                let _ = std::fs::remove_file(&marker);
            } else if nothing_left(&text) {
                crate::owned::write_atomic(&marker, b"")?;
            }
        }
        let mut body = if is_blank(&text) { pretty(&m)? } else { self.edited(&text, key, v, &m)? };
        let emptied = v.is_none() && nothing_left(&body);
        if emptied {
            // пустой объект человека возвращается одной парой скобок, а не с оставшимся от нас переносом
            body = collapsed(&body);
        }
        if emptied && !marker.exists() && !self.path.is_symlink() {
            // файл завели мы, и кроме наших строк в нём ничего не было
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        if !holds(&self.path, body.as_bytes()) {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("не удалось создать {}: {e}", dir.display()))?;
            }
            write_foreign(&self.path, body.as_bytes())?;
        }
        if emptied {
            let _ = std::fs::remove_file(&marker);
        }
        if returned {
            let _ = std::fs::remove_file(&hollow);
        }
        Ok(())
    }
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        let Some(cur) = cur else { return false };
        match (serde_json::from_str::<Value>(cur), serde_json::from_str::<Value>(applied)) {
            (Ok(a), Ok(b)) => a == b,
            _ => cur == applied,
        }
    }
}

fn js(s: &str) -> String {
    Value::String(s.into()).to_string()
}

/// Совпадение адреса без записи в журнале не подтверждает принадлежность настройки.
fn sync_fields(s: &dyn Store, l: &Ledger, on: bool, fields: &[(&str, String)]) -> Result<(), String> {
    let mut errors = Vec::new();
    for (k, want) in fields {
        let result = if on { l.apply(s, k, want) } else { l.release(s, k).map(|_| ()) };
        if let Err(err) = result {
            errors.push(format!("{k}: {err}"));
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join(", ")) }
}

// ---------- Claude Code ----------

/// Папка настроек программы: из переменной окружения, иначе `usual` в домашней папке. Программа, открытая из Windows,
/// получает переменную пользователя, а без неё — компьютера. Своей у AIRoute нет: main её убирает.
fn tool_home(variable: &str, usual: &str) -> PathBuf {
    let own = std::env::var(variable).ok().filter(|v| !v.trim().is_empty());
    let given = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
    let set = own.or_else(|| given(platform::get_user_env_opt(variable).ok().flatten())).or_else(|| given(platform::machine_env(variable)));
    home_from(set.as_deref().map(platform::expand_vars), &home_dir(), usual)
}

fn home_from(set: Option<String>, home: &Path, usual: &str) -> PathBuf {
    set.map(PathBuf::from).unwrap_or_else(|| home.join(usual))
}

/// Папка настроек Claude Code: CLAUDE_CONFIG_DIR из окружения пользователя или ~/.claude.
pub fn claude_home() -> PathBuf {
    tool_home("CLAUDE_CONFIG_DIR", ".claude")
}

pub fn claude_settings_path() -> PathBuf {
    claude_home().join("settings.json")
}

/// Учёт у каждой папки свой: запись о прежней нельзя принять за запись о новой. `usual` — ~/.claude.
fn claude_store_in(folder: &Path, usual: &Path, backup_dir: &Path) -> JsonFieldStore {
    let same = Path::new(&dir_key(&folder.to_string_lossy())) == Path::new(&dir_key(&usual.to_string_lossy()));
    JsonFieldStore {
        ns: if same { "claude".into() } else { format!("claude@{}", folder.display()) },
        path: folder.join("settings.json"),
        jsonc: false,
        parent: Some("env".into()),
        backup_dir: backup_dir.to_path_buf(),
    }
}

pub fn claude_store() -> JsonFieldStore {
    claude_store_in(&claude_home(), &home_dir().join(".claude"), &app_dir().join("backups"))
}

pub fn set_claude_code(on: bool, port: u16) -> Result<(), String> {
    let (usual, backups) = (home_dir().join(".claude"), app_dir().join("backups"));
    let installed = || tools::installed(Tool::ClaudeCode);
    connect_claude(&claude_home(), &usual, &backups, &Ledger::standard(), installed, on, port)
}

/// Возвращает прежние значения во всех папках, откуда Claude Code переехал.
fn release_moved_claude(current: &str, usual: &Path, backups: &Path, l: &Ledger, port: u16) -> Result<(), String> {
    let mut old: Vec<String> = l.entries()?.iter().filter_map(|k| k.rsplit_once(':').map(|(ns, _)| ns.to_string()))
        .filter(|ns| (ns == "claude" || ns.starts_with("claude@")) && ns != current).collect();
    old.dedup();
    let errors: Vec<String> = old.into_iter().filter_map(|ns| {
        let folder = ns.strip_prefix("claude@").map_or_else(|| usual.to_path_buf(), PathBuf::from);
        if !reachable(&folder) {
            return None;
        }
        let store = JsonFieldStore { ns, ..claude_store_in(&folder, usual, backups) };
        sync_claude(&store, l, false, port).err()
    }).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

/// Подключать есть куда, когда стоит сама программа или есть её папка (ею пользуются и вкладка Code в Claude,
/// и VS Code). Иначе в домашней папке ничего не заводим: появится программа — подключим при следующем применении.
fn connect_claude(folder: &Path, usual: &Path, backups: &Path, l: &Ledger, installed: impl FnOnce() -> bool, on: bool, port: u16) -> Result<(), String> {
    let store = claude_store_in(folder, usual, backups);
    let moved = release_moved_claude(&store.ns, usual, backups, l, port);
    // нет самого диска — вернуть прежние значения сейчас некуда, запись о них остаётся до его возвращения
    if on && !folder.is_dir() && !installed() || !on && !reachable(folder) {
        return moved;
    }
    moved.and(sync_claude(&store, l, on, port))
}

/// Стоит ли в настройках Claude Code адрес релея.
pub fn claude_connected(port: u16) -> bool {
    claude_store().get("HTTPS_PROXY").is_ok_and(|v| v == Some(js(&relay_url(port))))
}

pub fn sync_claude(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = js(&relay_url(port));
    sync_fields(s, l, on, &[("HTTPS_PROXY", url.clone()), ("HTTP_PROXY", url), ("NO_PROXY", js(NO_PROXY_LIST))])
}

// ---------- Antigravity ----------

fn antigravity_product_settings(product: &str) -> PathBuf {
    let usual = if cfg!(target_os = "macos") { "Library/Application Support" } else { ".config" };
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join(usual));
    base.join(product).join("User").join("settings.json")
}

pub fn antigravity_settings_path() -> PathBuf {
    antigravity_product_settings("Antigravity")
}

pub fn antigravity_ide_settings_path() -> PathBuf {
    antigravity_product_settings("Antigravity IDE")
}

/// Прежние версии читают настройки из папки «Antigravity», редактор Antigravity IDE — из своей.
fn antigravity_stores() -> [JsonFieldStore; 2] {
    [("antigravity", antigravity_settings_path()), ("antigravity_ide", antigravity_ide_settings_path())]
        .map(|(ns, path)| JsonFieldStore { ns: ns.into(), path, jsonc: true, parent: None, backup_dir: app_dir().join("backups") })
}

/// Стоит ли программа, чей это файл настроек: есть ли её папка.
fn product_installed(s: &JsonFieldStore) -> bool {
    s.path.parent().and_then(Path::parent).is_some_and(Path::exists)
}

pub fn antigravity_installed() -> bool {
    antigravity_stores().iter().any(product_installed)
}

pub fn set_antigravity(on: bool, port: u16) -> Result<(), String> {
    sync_antigravity_products(&antigravity_stores(), &Ledger::standard(), on, port)
}

/// Включает там, где программа есть; снимает везде. Сбой в одной не мешает другой.
pub fn sync_antigravity_products(stores: &[JsonFieldStore], l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    if on && !stores.iter().any(product_installed) {
        return Err("Antigravity не найден на этом компьютере".into());
    }
    let targets = stores.iter().filter(|s| !on || product_installed(s));
    let errors: Vec<String> = targets.filter_map(|s| sync_antigravity(s, l, on, port).err()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

pub fn sync_antigravity(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = js(&relay_url(port));
    sync_fields(s, l, on, &[("http.proxy", url), ("http.proxySupport", js("override"))])
}

// ---------- переменные окружения ----------

pub fn set_env_vars(on: bool, port: u16) -> Result<(), String> {
    sync_env(&platform::EnvStore, &Ledger::standard(), on, port)
}

pub fn sync_env(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = relay_url(port);
    sync_fields(s, l, on, &[("HTTPS_PROXY", url.clone()), ("HTTP_PROXY", url), ("NO_PROXY", NO_PROXY_LIST.to_string())])
}

// ---------- .env Codex ----------

/// Папка настроек Codex: CODEX_HOME из окружения пользователя или ~/.codex.
pub fn codex_home() -> PathBuf {
    tool_home("CODEX_HOME", ".codex")
}

pub fn codex_env_store() -> DotenvStore {
    DotenvStore { path: codex_home().join(".env") }
}

/// Стоит ли в .env Codex адрес релея.
pub fn codex_connected(port: u16) -> bool {
    codex_env_store().get("HTTPS_PROXY").is_ok_and(|v| v == Some(relay_url(port)))
}

/// true — файл .env изменился: уже запущенной службе Codex нужно перечитать его.
pub fn set_codex_env(on: bool, port: u16) -> Result<bool, String> {
    let installed = || codex_present(tools::installed(Tool::CodexCli), platform::installed_apps);
    connect_codex(&codex_home(), &home_dir().join(".codex"), &Ledger::standard(), installed, on, port)
}

/// Приложение ChatGPT запускает тот же codex.exe, а настройки прокси Windows тот не читает:
/// без .env уже первый запуск приложения идёт к chatgpt.com напрямую.
fn codex_present(cli: bool, apps: impl FnOnce() -> HashMap<String, bool>) -> bool {
    cli || apps().get("chatgpt") == Some(&true)
}

/// `home` — папка, которую читает Codex сейчас, `usual` — ~/.codex.
fn connect_codex(home: &Path, usual: &Path, l: &Ledger, installed: impl FnOnce() -> bool, on: bool, port: u16) -> Result<bool, String> {
    if home != usual {
        // CODEX_HOME переехал: в прежней папке нашим строкам делать нечего
        clear_codex_env(&DotenvStore { path: usual.join(".env") })?;
    } else if on && !home.is_dir() && installed() {
        // установлен, но ещё не запускался: папки нет, а без .env он пойдёт напрямую
        std::fs::create_dir_all(home).map_err(|e| format!("не удалось создать {}: {e}", home.display()))?;
    }
    let store = DotenvStore { path: home.join(".env") };
    let before = std::fs::read(&store.path).ok();
    sync_codex_env(&store, l, on, port)?;
    Ok(std::fs::read(&store.path).ok() != before)
}

/// Убирает помеченные строки AIRoute без учёта: запись в учёте относится уже к другой папке.
fn clear_codex_env(s: &DotenvStore) -> Result<(), String> {
    ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"].iter().try_for_each(|k| s.set(k, None))
}

pub fn sync_codex_env(s: &DotenvStore, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    // папки нет — Codex здесь не ставили, и заводить её за него незачем
    if on && !s.path.parent().is_some_and(Path::is_dir) {
        return Ok(());
    }
    // те же три значения, что и в переменных окружения
    sync_env(s, l, on, port)
}

/// Codex CLI держит отдельную фоновую службу, которая читает .env только при запуске: со старым файлом она ходит
/// в сеть по-старому. Останавливаем её, при следующем обращении codex запустит новую. Без запущенного codex
/// останавливать нечего.
pub fn stop_codex_daemon() {
    if !tools::running(Tool::CodexCli) {
        return;
    }
    let Some(exe) = tools::find(Tool::CodexCli, &tools::Places::system()) else { return };
    let mut command = std::process::Command::new(exe);
    command.args(["app-server", "daemon", "stop"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // служба своя у каждой папки настроек, а унаследованной CODEX_HOME у AIRoute нет
    command.env("CODEX_HOME", codex_home());
    platform::hide_console(&mut command);
    if let Ok(mut child) = command.spawn() {
        std::thread::spawn(move || child.wait());
    }
}

// ---------- остатки после потерянного учёта ----------

/// Учёт пропал, а Windows всё ещё указывает на наш PAC: значит, наши адреса в переменных и настройках программ —
/// тоже остатки. Берём их на учёт как появившиеся на пустом месте, иначе выключение вернуло бы их же.
pub fn adopt_leftovers(port: u16) -> Result<(), String> {
    let l = Ledger::standard();
    let url = relay_url(port);
    let plain = [("HTTPS_PROXY", url.clone()), ("HTTP_PROXY", url.clone()), ("NO_PROXY", NO_PROXY_LIST.to_string())];
    let claude = [("HTTPS_PROXY", js(&url)), ("HTTP_PROXY", js(&url)), ("NO_PROXY", js(NO_PROXY_LIST))];
    let editor = [("http.proxy", js(&url)), ("http.proxySupport", js("override"))];
    let [first, second] = antigravity_stores();
    let results = [
        adopt_ours(&platform::EnvStore, &l, &url, &plain),
        adopt_ours(&codex_env_store(), &l, &url, &plain),
        adopt_ours(&claude_store(), &l, &url, &claude),
        adopt_ours(&first, &l, &url, &editor),
        adopt_ours(&second, &l, &url, &editor),
    ];
    let errors: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

/// Берёт на учёт поля с нашими значениями, если среди них есть сам адрес релея: без него совпадение случайно.
fn adopt_ours(s: &dyn Store, l: &Ledger, url: &str, fields: &[(&str, String)]) -> Result<(), String> {
    let mut ours = Vec::new();
    for (key, want) in fields {
        if s.get(key)?.as_ref() == Some(want) {
            ours.push((key, want));
        }
    }
    if !ours.iter().any(|(_, want)| want.contains(url)) {
        return Ok(());
    }
    ours.into_iter().try_for_each(|(key, want)| l.adopt(s, key, None, want))
}

// ---------- обёртка codex.cmd от версий до 2.5 ----------

pub fn codex_wrapper_dir() -> PathBuf {
    home_dir().join(".codex-proxy").join("bin")
}

/// Одна и та же папка в разной записи: без учёта регистра и черты в конце.
fn dir_key(dir: &str) -> String {
    dir.trim_end_matches(['\\', '/']).to_lowercase()
}

fn same_dir(a: &str, b: &Path) -> bool {
    dir_key(&platform::expand_vars(a)) == dir_key(&b.to_string_lossy())
}

/// Codex сам читает .env, поэтому обёртка и её запись в PATH больше не нужны.
pub fn remove_codex_wrapper() -> Result<(), String> {
    cleanup_codex_wrapper(&codex_wrapper_dir(), platform::get_user_path(), platform::set_user_path)
}

/// Свою папку AIRoute убирает, когда в ней ничего не осталось; чужие файлы рядом не трогает.
fn cleanup_codex_wrapper(dir: &Path, cur: Result<String, String>, write: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let path = rewrite_path(cur, dir, write);
    let wrapper = dir.join("codex.cmd");
    let removed = match std::fs::remove_file(&wrapper) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("не удалось удалить {}: {e}", wrapper.display())),
        _ => Ok(()),
    };
    // не пустые папки remove_dir не удаляет
    let _ = std::fs::remove_dir(dir);
    if let Some(parent) = dir.parent() {
        let _ = std::fs::remove_dir(parent);
    }
    path.and(removed)
}

// ---------- PATH пользователя ----------

/// Дописывает папку в конец PATH пользователя, если её там нет. Остальные записи не трогает.
pub fn user_path_append(dir: &Path) -> Result<(), String> {
    let cur = platform::get_user_path()?;
    match path_appended(&cur, dir) {
        Some(new) => platform::set_user_path(&new),
        None => Ok(()),
    }
}

fn path_appended(cur: &str, dir: &Path) -> Option<String> {
    let sep = if cfg!(windows) { ';' } else { ':' };
    if cur.split(sep).any(|d| !d.is_empty() && same_dir(d, dir)) {
        return None;
    }
    let head = cur.trim_end_matches(sep);
    let dir = dir.to_string_lossy();
    Some(if head.is_empty() { dir.into_owned() } else { format!("{head}{sep}{dir}") })
}

/// PATH в учёте нет и вернуть его нечем: не прочитали — не пишем.
fn rewrite_path(cur: Result<String, String>, dir: &Path, write: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let cur = cur?;
    let nv = path_with(&cur, dir);
    if nv == cur {
        return Ok(());
    }
    write(&nv)
}

/// PATH без нашей папки; остальные записи на месте.
pub fn path_with(cur: &str, dir: &Path) -> String {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let parts: Vec<&str> = cur.split(sep).collect();
    let ours = |d: &&str| !d.is_empty() && same_dir(d, dir);
    if !parts.iter().any(ours) {
        return cur.to_string();
    }
    parts.iter().filter(|d| !ours(d)).copied().collect::<Vec<_>>().join(&sep.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_path_is_never_overwritten() {
        let dir = Path::new("/ours");
        let e = rewrite_path(Err("не удалось прочитать Path".into()), dir, |_| panic!("запись после неудачного чтения"));
        assert_eq!(e, Err("не удалось прочитать Path".into()));
        rewrite_path(Ok("/x".into()), dir, |_| panic!("менять нечего")).unwrap();
    }

    #[test]
    fn old_wrapper_and_its_path_entry_are_removed() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".codex-proxy").join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("codex.cmd"), "@echo off").unwrap();
        let sep = if cfg!(windows) { ";" } else { ":" };
        let path = format!("{}{sep}/x{sep}/y", dir.display());
        let mut written = None;
        cleanup_codex_wrapper(&dir, Ok(path), |v| {
            written = Some(v.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(written, Some(format!("/x{sep}/y")));
        assert!(!home.path().join(".codex-proxy").exists());
        // повторная уборка ничего не пишет
        cleanup_codex_wrapper(&dir, Ok(format!("/x{sep}/y")), |_| panic!("менять нечего")).unwrap();
    }

    #[test]
    fn foreign_files_keep_the_wrapper_folder() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".codex-proxy").join("bin");
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["codex.cmd", "mine.cmd"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        cleanup_codex_wrapper(&dir, Ok(String::new()), |_| panic!("менять нечего")).unwrap();
        assert!(!dir.join("codex.cmd").exists() && dir.join("mine.cmd").exists());
    }

    #[test]
    fn path_gets_a_folder_once_at_the_end() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let dir = Path::new("/h/.local/bin");
        assert_eq!(path_appended("", dir), Some("/h/.local/bin".into()));
        assert_eq!(path_appended(&format!("/a{sep}{sep}/b{sep}"), dir), Some(format!("/a{sep}{sep}/b{sep}/h/.local/bin")));
        assert_eq!(path_appended(&format!("/a{sep}/H/.LOCAL/bin/"), dir), None);
    }

    fn book(dir: &Path) -> Ledger {
        Ledger::at(dir.join("owned.json"))
    }

    #[test]
    fn the_chatgpt_app_counts_as_codex() {
        let apps = |on| move || HashMap::from([("chatgpt".to_string(), on), ("claude".to_string(), true)]);
        assert!(codex_present(false, apps(true)));
        assert!(codex_present(true, apps(false)));
        assert!(!codex_present(false, apps(false)));
    }

    #[test]
    fn a_tool_that_is_absent_gets_nothing_in_the_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let l = book(home.path());
        let claude = home.path().join(".claude");
        let backups = home.path().join("backups");
        let claude_code = |installed, on| connect_claude(&claude, &claude, &backups, &l, move || installed, on, 18765).unwrap();
        claude_code(false, true);
        let codex = home.path().join(".codex");
        assert!(!connect_codex(&codex, &codex, &l, || false, true, 18765).unwrap());
        assert!(!claude.exists() && !codex.exists());
        // появилась программа — подключается при следующем применении
        claude_code(true, true);
        assert!(connect_codex(&codex, &codex, &l, || true, true, 18765).unwrap());
        assert!(std::fs::read_to_string(claude.join("settings.json")).unwrap().contains("18765"));
        assert!(std::fs::read_to_string(codex.join(".env")).unwrap().contains("HTTPS_PROXY=http://127.0.0.1:18765"));
        // без изменений служба Codex не нуждается в перезапуске, при выключении — нуждается
        assert!(!connect_codex(&codex, &codex, &l, || true, true, 18765).unwrap());
        claude_code(true, false);
        assert!(connect_codex(&codex, &codex, &l, || true, false, 18765).unwrap());
        assert!(!codex.join(".env").exists());
        assert!(!claude.join("settings.json").exists(), "файл завели мы");
    }

    #[test]
    fn an_empty_or_filled_file_of_the_person_stays() {
        for (text, after) in [("{}\n", "{}\n"), ("{\"model\": \"opus\"}", "{\"model\": \"opus\"}")] {
            let home = tempfile::tempdir().unwrap();
            let l = book(home.path());
            let path = home.path().join("settings.json");
            std::fs::write(&path, text).unwrap();
            let store = JsonFieldStore { ns: "claude".into(), path: path.clone(), jsonc: false, parent: Some("env".into()), backup_dir: home.path().join("backups") };
            sync_claude(&store, &l, true, 18765).unwrap();
            assert!(std::fs::read_to_string(&path).unwrap().contains("18765"));
            sync_claude(&store, &l, false, 18765).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), after);
        }
    }

    #[test]
    fn moved_codex_home_leaves_nothing_in_the_usual_folder() {
        let home = tempfile::tempdir().unwrap();
        let l = book(home.path());
        let (usual, moved) = (home.path().join(".codex"), home.path().join("elsewhere"));
        for dir in [&usual, &moved] {
            std::fs::create_dir(dir).unwrap();
        }
        std::fs::write(usual.join(".env"), "KEY=1\n").unwrap();
        connect_codex(&usual, &usual, &l, || false, true, 18765).unwrap();
        connect_codex(&moved, &usual, &l, || false, true, 18765).unwrap();
        assert_eq!(std::fs::read_to_string(usual.join(".env")).unwrap(), "KEY=1\n");
        assert!(std::fs::read_to_string(moved.join(".env")).unwrap().contains("18765"));
        connect_codex(&moved, &usual, &l, || false, false, 18765).unwrap();
        assert!(!moved.join(".env").exists());
    }

    #[test]
    fn a_moved_claude_folder_leaves_nothing_in_the_earlier_ones() {
        let home = tempfile::tempdir().unwrap();
        let l = book(home.path());
        let backups = home.path().join("backups");
        let [usual, first, second] = ["usual", "first", "second"].map(|n| home.path().join(n));
        let text = "{\n  \"model\": \"opus\"\n}\n";
        for dir in [&usual, &first, &second] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("settings.json"), text).unwrap();
        }
        let read = |dir: &Path| std::fs::read_to_string(dir.join("settings.json")).unwrap();
        let connect = |folder: &Path, on| connect_claude(folder, &usual, &backups, &l, || false, on, 18765).unwrap();
        connect(&usual, true);
        connect(&first, true);
        assert_eq!(read(&usual), text);
        assert!(read(&first).contains("18765"));
        // повторное применение не должно принять запись о новой папке за запись о прежней
        connect(&first, true);
        connect(&second, true);
        assert_eq!((read(&usual), read(&first)), (text.into(), text.into()));
        assert!(read(&second).contains("18765"));
        connect(&second, false);
        assert_eq!(read(&second), text);
        assert!(l.entries().unwrap().is_empty());
        // переменную убрали, пока прокси был включён
        connect(&first, true);
        connect(&usual, false);
        assert_eq!(read(&first), text);
    }

    /// Было: диск с папкой отключили, запись об исходных значениях пропадала, и вернуть их было уже нечем.
    #[cfg(windows)]
    #[test]
    fn a_folder_on_an_absent_drive_keeps_its_record() {
        let Some(drive) = ('D'..='Z').rev().map(|c| PathBuf::from(format!("{c}:\\"))).find(|d| !d.exists()) else { return };
        let home = tempfile::tempdir().unwrap();
        let l = book(home.path());
        let (usual, backups, away) = (home.path().join(".claude"), home.path().join("backups"), drive.join("claude"));
        l.adopt(&claude_store_in(&away, &usual, &backups), "HTTPS_PROXY", Some("\"http://corp:3128\""), &js(&relay_url(18765))).unwrap();
        let kept = l.entries().unwrap();
        connect_claude(&away, &usual, &backups, &l, || false, false, 18765).unwrap();
        connect_claude(&usual, &usual, &backups, &l, || false, false, 18765).unwrap();
        assert_eq!(l.entries().unwrap(), kept);
        assert!(reachable(home.path()) && !reachable(&away));
    }

    /// Было: копии с ключами API оставались, если AIRoute этих настроек больше не касался.
    #[test]
    fn old_copies_go_even_if_the_settings_are_not_touched() {
        let d = tempfile::tempdir().unwrap();
        let file = |name: &str| d.path().join(name);
        std::fs::write(file("antigravity-settings.json.before-airoute"), "{\"key\":\"SECRET\"}").unwrap();
        std::fs::write(file("settings.json.before-airoute"), "{}\n").unwrap();
        std::fs::write(file("other.txt"), "x").unwrap();
        drop_old_copies(d.path());
        let mut left: Vec<_> = std::fs::read_dir(d.path()).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["other.txt", "settings.json.was-empty"]);
        drop_old_copies(&file("нет такой папки"));
    }

    #[test]
    fn leftovers_of_a_lost_ledger_are_not_kept_as_the_original() {
        let home = tempfile::tempdir().unwrap();
        let l = book(home.path());
        let url = relay_url(18765);
        let fields = [("HTTPS_PROXY", url.clone()), ("HTTP_PROXY", url.clone()), ("NO_PROXY", NO_PROXY_LIST.to_string())];
        let env = crate::owned::mem::MemStore::new("env");
        for (k, v) in &fields {
            env.put(k, Some(v));
        }
        env.put("HTTP_PROXY", Some("http://corp:3128"));
        adopt_ours(&env, &l, &url, &fields).unwrap();
        sync_env(&env, &l, true, 18765).unwrap();
        sync_env(&env, &l, false, 18765).unwrap();
        assert_eq!((env.val("HTTPS_PROXY"), env.val("NO_PROXY")), (None, None), "наше не стало исходным");
        assert_eq!(env.val("HTTP_PROXY").as_deref(), Some("http://corp:3128"), "чужое на месте");
        // одного списка исключений без адреса релея мало: он мог быть и своим
        env.put("NO_PROXY", Some(NO_PROXY_LIST));
        adopt_ours(&env, &l, &url, &fields).unwrap();
        assert!(l.entries().unwrap().is_empty());
    }

    #[test]
    fn a_tool_home_follows_its_variable() {
        assert_eq!(home_from(None, Path::new("/h"), ".codex"), Path::new("/h").join(".codex"));
        assert_eq!(home_from(Some("/elsewhere".into()), Path::new("/h"), ".claude"), PathBuf::from("/elsewhere"));
    }
}
