//! Claude Code, Antigravity, Codex CLI и .env Codex: прописываем им адрес релея.

use crate::config::{app_dir, home_dir, relay_url, NO_PROXY_LIST};
use crate::dotenv::DotenvStore;
use crate::owned::{Ledger, Store};
use crate::platform;
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Один снимок файла до первой правки AIRoute (на случай ручного отката). Повторно не перезаписывается.
fn backup_once(path: &Path, dir: &Path, prefix: &str) -> Result<(), String> {
    let name = format!("{prefix}{}.before-airoute", path.file_name().unwrap_or_default().to_string_lossy());
    let dst = dir.join(name);
    if dst.exists() {
        return Ok(());
    }
    match std::fs::read(path) {
        Ok(b) => crate::owned::write_atomic(&dst, &b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("не удалось прочитать {}: {e}", path.display())),
    }
}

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

/// Текст с изменённым полем верхнего уровня и прежними комментариями и оформлением. m — каким должен стать объект.
fn edited(path: &Path, text: &str, key: &str, v: Option<&str>, m: &Map<String, Value>) -> Result<String, String> {
    let new = crate::jsonc::set_field(text, key, v).filter(|new| parse_obj(path, new, true).as_ref() == Ok(m));
    new.ok_or_else(|| format!("не удалось изменить {key} в {} — поправьте файл вручную", path.display()))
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
        match &self.parent {
            Some(p) => {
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
                if o.is_empty() {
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
        // Имя копии Claude Code не меняется: она уже лежит у пользователей. У остальных — с приставкой,
        // иначе settings.json двух программ делят одно имя и вторая копия не делается.
        let prefix = if self.ns == "claude" { String::new() } else { format!("{}-", self.ns) };
        backup_once(&self.path, &self.backup_dir, &prefix)?;
        let body = if self.jsonc && self.parent.is_none() && !is_blank(&text) { edited(&self.path, &text, key, v, &m)? } else { pretty(&m)? };
        if holds(&self.path, body.as_bytes()) {
            return Ok(());
        }
        crate::owned::write_atomic(&self.path, body.as_bytes())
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
        let result = if on { l.apply(s, k, want, false) } else { l.release(s, k).map(|_| ()) };
        if let Err(err) = result {
            errors.push(format!("{k}: {err}"));
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join(", ")) }
}

// ---------- Claude Code ----------

pub fn claude_settings_path() -> PathBuf {
    home_dir().join(".claude").join("settings.json")
}

pub fn claude_store() -> JsonFieldStore {
    JsonFieldStore {
        ns: "claude".into(),
        path: claude_settings_path(),
        jsonc: false,
        parent: Some("env".into()),
        backup_dir: app_dir().join("backups"),
    }
}

pub fn set_claude_code(on: bool, port: u16) -> Result<(), String> {
    sync_claude(&claude_store(), &Ledger::standard(), on, port)
}

pub fn sync_claude(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = js(&relay_url(port));
    sync_fields(s, l, on, &[("HTTPS_PROXY", url.clone()), ("HTTP_PROXY", url), ("NO_PROXY", js(NO_PROXY_LIST))])
}

// ---------- Antigravity ----------

fn antigravity_product_settings(product: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join(".config"));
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

/// Только папка по умолчанию: Codex с CODEX_HOME в другом месте сюда не смотрит.
pub fn codex_env_store() -> DotenvStore {
    DotenvStore { path: home_dir().join(".codex").join(".env") }
}

pub fn set_codex_env(on: bool, port: u16) -> Result<(), String> {
    sync_codex_env(&codex_env_store(), &Ledger::standard(), on, port)
}

pub fn sync_codex_env(s: &DotenvStore, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    // папки нет — Codex здесь не ставили, и заводить её за него незачем
    if on && !s.path.parent().is_some_and(Path::is_dir) {
        return Ok(());
    }
    // те же три значения, что и в переменных окружения
    sync_env(s, l, on, port)
}

// ---------- Codex CLI ----------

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

/// Где искать codex: PATH этого процесса, PATH пользователя и обычные папки установщиков. Каждая — один раз,
/// своя обёртка не в счёт.
fn codex_search_dirs(path_lists: &[String], extra: &[PathBuf], wrapper: &Path) -> Vec<PathBuf> {
    let listed = path_lists.iter().flat_map(std::env::split_paths).map(|d| PathBuf::from(platform::expand_vars(&d.to_string_lossy())));
    let mut seen = HashSet::from([dir_key(&wrapper.to_string_lossy())]);
    listed.chain(extra.iter().cloned()).filter(|d| !d.as_os_str().is_empty() && seen.insert(dir_key(&d.to_string_lossy()))).collect()
}

pub fn find_real_codex() -> Option<PathBuf> {
    let paths = [std::env::var("PATH").unwrap_or_default(), platform::get_user_path().unwrap_or_default()];
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let installers = [
        PathBuf::from(appdata).join("npm"),
        home_dir().join(".bun").join("bin"),
        PathBuf::from(local).join("pnpm"),
        home_dir().join("scoop").join("shims"),
    ];
    let dirs = codex_search_dirs(&paths, &installers, &codex_wrapper_dir());
    dirs.iter().flat_map(|d| ["codex.cmd", "codex.exe", "codex.bat"].map(|n| d.join(n))).find(|p| p.is_file())
}

pub fn write_codex_wrapper(port: u16) -> Result<Option<PathBuf>, String> {
    let dir = codex_wrapper_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать {}: {e}", dir.display()))?;
    let real = find_real_codex();
    let (path, body) = (dir.join("codex.cmd"), wrapper_bytes(real.as_deref(), port));
    if !holds(&path, &body) {
        std::fs::write(path, body).map_err(|e| format!("Не удалось создать обёртку: {e}"))?;
    }
    Ok(real)
}

/// Содержимое codex.cmd.
fn wrapper_bytes(real: Option<&Path>, port: u16) -> Vec<u8> {
    let url = relay_url(port);
    let mut s = String::new();
    s.push_str("@echo off\r\nrem Обёртка над командой codex: подставляет прокси и передаёт управление настоящему codex. Создана AIRoute.\r\nsetlocal\r\n");
    for k in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy", "CODEX_PROXY_URL"] {
        s.push_str(&format!("set \"{k}={url}\"\r\n"));
    }
    s.push_str(&format!("set \"NO_PROXY={NO_PROXY_LIST}\"\r\nset \"no_proxy={NO_PROXY_LIST}\"\r\n"));
    match real {
        Some(p) => s.push_str(&format!("call \"{}\" %*\r\n", p.display())),
        None => {
            s.push_str("set \"REAL=\"\r\nfor /f \"delims=\" %%i in ('where codex.cmd codex.exe 2^>nul ^| findstr /v /i /c:\".codex-proxy\"') do if not defined REAL set \"REAL=%%i\"\r\n");
            s.push_str("if not defined REAL (\r\n  echo Codex CLI не найден. Установите его: npm i -g @openai/codex 1>&2\r\n  exit /b 1\r\n)\r\ncall \"%REAL%\" %*\r\n");
        }
    }
    s.push_str("exit /b %ERRORLEVEL%\r\n");
    // cmd.exe читает .cmd в кодировке OEM (для русской Windows это CP866)
    let (bytes, _, _) = encoding_rs::IBM866.encode(&s);
    bytes.into_owned()
}

pub fn set_codex_cli(on: bool, port: u16) -> Result<Option<String>, String> {
    if on {
        let real = write_codex_wrapper(port)?;
        user_path_prepend(&codex_wrapper_dir(), true)?;
        Ok(real.is_none().then(|| "Обёртка codex установлена, но сам Codex CLI не найден. Установите его: npm i -g @openai/codex".into()))
    } else {
        // ошибка с PATH не должна оставить обёртку: с выключенным релеем она вела бы в никуда
        let path = user_path_prepend(&codex_wrapper_dir(), false);
        // обёртка лежит в собственной папке AIRoute; чужие файлы рядом не трогаем
        let w = codex_wrapper_dir().join("codex.cmd");
        let removed = match std::fs::remove_file(&w) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("не удалось удалить {}: {e}", w.display())),
            _ => Ok(None),
        };
        path.and(removed)
    }
}

/// Добавляет папку в начало PATH пользователя или убирает её. Остальные записи PATH не трогает,
/// включая пустые и порядок, и не пишет реестр, если менять нечего.
pub fn user_path_prepend(dir: &Path, add: bool) -> Result<(), String> {
    rewrite_path(platform::get_user_path(), dir, add, platform::set_user_path)
}

/// PATH в учёте нет и вернуть его нечем: не прочитали — не пишем.
fn rewrite_path(cur: Result<String, String>, dir: &Path, add: bool, write: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let cur = cur?;
    let nv = path_with(&cur, dir, add);
    if nv == cur {
        return Ok(());
    }
    write(&nv)
}

pub fn path_with(cur: &str, dir: &Path, add: bool) -> String {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let parts: Vec<&str> = if cur.is_empty() { vec![] } else { cur.split(sep).collect() };
    let ours = |d: &&str| !d.is_empty() && same_dir(d, dir);
    if add {
        if parts.first().is_some_and(&ours) && parts.iter().filter(|d| ours(d)).count() == 1 {
            return cur.to_string();
        }
        let mut v: Vec<String> = vec![dir.to_string_lossy().into_owned()];
        v.extend(parts.iter().filter(|d| !ours(d)).map(|d| d.to_string()));
        v.join(&sep.to_string())
    } else {
        if !parts.iter().any(ours) {
            return cur.to_string();
        }
        parts.iter().filter(|d| !ours(d)).copied().collect::<Vec<_>>().join(&sep.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "@echo off\r\nrem Обёртка над командой codex: подставляет прокси и передаёт управление настоящему codex. Создана AIRoute.\r\nsetlocal\r\n\
set \"HTTPS_PROXY=http://127.0.0.1:18765\"\r\nset \"HTTP_PROXY=http://127.0.0.1:18765\"\r\nset \"https_proxy=http://127.0.0.1:18765\"\r\n\
set \"http_proxy=http://127.0.0.1:18765\"\r\nset \"CODEX_PROXY_URL=http://127.0.0.1:18765\"\r\n\
set \"NO_PROXY=localhost,127.0.0.1,::1\"\r\nset \"no_proxy=localhost,127.0.0.1,::1\"\r\n";

    fn cp866(s: &str) -> Vec<u8> {
        encoding_rs::IBM866.encode(s).0.into_owned()
    }

    #[test]
    fn codex_folders_are_searched_once_each() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let lists = [["/a", "/B/", "", "/wrap"].join(sep), ["/b", "/c", "/A"].join(sep)];
        let extra = [PathBuf::from("/c/"), PathBuf::from("/d")];
        let got = codex_search_dirs(&lists, &extra, Path::new("/Wrap/"));
        assert_eq!(got, ["/a", "/B/", "/c", "/d"].map(PathBuf::from));
    }

    #[test]
    fn unreadable_path_is_never_overwritten() {
        let dir = Path::new("/ours");
        for add in [true, false] {
            let e = rewrite_path(Err("не удалось прочитать Path".into()), dir, add, |_| panic!("запись после неудачного чтения"));
            assert_eq!(e, Err("не удалось прочитать Path".into()));
        }
        let mut written = None;
        rewrite_path(Ok(String::new()), dir, true, |v| {
            written = Some(v.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(written.as_deref(), Some("/ours"));
        rewrite_path(Ok("/x".into()), dir, false, |_| panic!("менять нечего")).unwrap();
    }

    #[test]
    fn wrapper_exact_bytes() {
        let real = wrapper_bytes(Some(Path::new(r"C:\Пользователи\npm\codex.cmd")), 18765);
        assert_eq!(real, cp866(&format!("{HEAD}call \"C:\\Пользователи\\npm\\codex.cmd\" %*\r\nexit /b %ERRORLEVEL%\r\n")));
        let search = "set \"REAL=\"\r\nfor /f \"delims=\" %%i in ('where codex.cmd codex.exe 2^>nul ^| findstr /v /i /c:\".codex-proxy\"') do if not defined REAL set \"REAL=%%i\"\r\n\
if not defined REAL (\r\n  echo Codex CLI не найден. Установите его: npm i -g @openai/codex 1>&2\r\n  exit /b 1\r\n)\r\ncall \"%REAL%\" %*\r\n";
        assert_eq!(wrapper_bytes(None, 18765), cp866(&format!("{HEAD}{search}exit /b %ERRORLEVEL%\r\n")));
    }
}
