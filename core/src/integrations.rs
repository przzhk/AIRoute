//! Claude Code, Antigravity и Codex CLI: прописываем им адрес релея.

use crate::config::{app_dir, home_dir, relay_url, NO_PROXY_LIST};
use crate::owned::{Ledger, Store};
use crate::platform;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Один снимок файла до первой правки AIRoute (на случай ручного отката). Повторно не перезаписывается.
fn backup_once(path: &Path, dir: &Path) -> Result<(), String> {
    let name = format!("{}.before-airoute", path.file_name().unwrap_or_default().to_string_lossy());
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

fn read_obj(path: &Path, jsonc: bool) -> Result<Map<String, Value>, String> {
    let s = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(e.to_string()),
    };
    let s = s.trim_start_matches('\u{feff}');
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

fn write_obj(path: &Path, m: &Map<String, Value>) -> Result<(), String> {
    let body = serde_json::to_string_pretty(m).map_err(|e| e.to_string())? + "\n";
    crate::owned::write_atomic(path, body.as_bytes())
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
        let m = read_obj(&self.path, self.jsonc)?;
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
        let mut m = read_obj(&self.path, self.jsonc)?;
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
                match val {
                    Some(x) => o.insert(key.into(), x),
                    None => o.remove(key),
                };
                if o.is_empty() {
                    m.remove(p);
                } else {
                    m.insert(p.clone(), Value::Object(o));
                }
            }
            None => {
                match val {
                    Some(x) => m.insert(key.into(), x),
                    None => m.remove(key),
                };
            }
        }
        backup_once(&self.path, &self.backup_dir)?;
        write_obj(&self.path, &m)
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

/// Ставит или снимает набор полей через учёт. `legacy` — какие поля без записи в учёте считать
/// оставленными старой версией AIRoute (только точное совпадение с нашим значением).
fn sync_fields(s: &dyn Store, l: &Ledger, on: bool, fields: &[(&str, String, bool)]) -> Result<(), String> {
    for (k, want, legacy_ok) in fields {
        if on {
            let legacy = *legacy_ok && !l.has(s, k)? && s.owns(k, s.get(k)?.as_deref(), want);
            l.apply(s, k, want, legacy)?;
        } else {
            l.release(s, k)?;
        }
    }
    Ok(())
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
    sync_fields(s, l, on, &[("HTTPS_PROXY", url.clone(), true), ("HTTP_PROXY", url, true), ("NO_PROXY", js(NO_PROXY_LIST), false)])
}

// ---------- Antigravity ----------

pub fn antigravity_settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join(".config"));
    base.join("Antigravity").join("User").join("settings.json")
}

pub fn antigravity_installed() -> bool {
    antigravity_settings_path().parent().and_then(|p| p.parent()).is_some_and(|p| p.exists())
}

pub fn antigravity_store() -> JsonFieldStore {
    JsonFieldStore { ns: "antigravity".into(), path: antigravity_settings_path(), jsonc: true, parent: None, backup_dir: app_dir().join("backups") }
}

pub fn set_antigravity(on: bool, port: u16) -> Result<(), String> {
    if !antigravity_installed() {
        return if on { Err("Antigravity не найден на этом компьютере".into()) } else { Ok(()) };
    }
    sync_antigravity(&antigravity_store(), &Ledger::standard(), on, port)
}

pub fn sync_antigravity(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = js(&relay_url(port));
    // http.proxySupport считаем оставленным старой версией, только если и http.proxy — её
    let legacy_proxy = !l.has(s, "http.proxy")? && s.owns("http.proxy", s.get("http.proxy")?.as_deref(), &url);
    sync_fields(s, l, on, &[("http.proxy", url, true), ("http.proxySupport", js("override"), legacy_proxy)])
}

// ---------- переменные окружения ----------

pub fn set_env_vars(on: bool, port: u16) -> Result<(), String> {
    sync_env(&platform::EnvStore, &Ledger::standard(), on, port)
}

pub fn sync_env(s: &dyn Store, l: &Ledger, on: bool, port: u16) -> Result<(), String> {
    let url = relay_url(port);
    sync_fields(s, l, on, &[("HTTPS_PROXY", url.clone(), true), ("HTTP_PROXY", url, true), ("NO_PROXY", NO_PROXY_LIST.to_string(), false)])
}

// ---------- Codex CLI ----------

pub fn codex_wrapper_dir() -> PathBuf {
    home_dir().join(".codex-proxy").join("bin")
}

fn same_dir(a: &str, b: &Path) -> bool {
    let a = platform::expand_vars(a);
    Path::new(a.trim_end_matches(['\\', '/'])).to_string_lossy().to_lowercase() == b.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

pub fn find_real_codex() -> Option<PathBuf> {
    let wrap = codex_wrapper_dir();
    let mut dirs: Vec<PathBuf> = vec![];
    for src in [std::env::var("PATH").unwrap_or_default(), platform::get_user_path()] {
        for d in std::env::split_paths(&src) {
            dirs.push(PathBuf::from(platform::expand_vars(&d.to_string_lossy())));
        }
    }
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    dirs.push(PathBuf::from(&appdata).join("npm"));
    dirs.push(home_dir().join(".bun").join("bin"));
    dirs.push(PathBuf::from(&local).join("pnpm"));
    dirs.push(home_dir().join("scoop").join("shims"));
    for d in dirs {
        if d.as_os_str().is_empty() || same_dir(&d.to_string_lossy(), &wrap) {
            continue;
        }
        for n in ["codex.cmd", "codex.exe", "codex.bat"] {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn write_codex_wrapper(port: u16) -> Result<Option<PathBuf>, String> {
    let dir = codex_wrapper_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не удалось создать {}: {e}", dir.display()))?;
    let real = find_real_codex();
    let url = relay_url(port);
    let mut s = String::new();
    s.push_str("@echo off\r\nrem Обёртка над командой codex: подставляет прокси и передаёт управление настоящему codex. Создана AIRoute.\r\nsetlocal\r\n");
    for k in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy", "CODEX_PROXY_URL"] {
        s.push_str(&format!("set \"{k}={url}\"\r\n"));
    }
    s.push_str(&format!("set \"NO_PROXY={NO_PROXY_LIST}\"\r\nset \"no_proxy={NO_PROXY_LIST}\"\r\n"));
    match &real {
        Some(p) => s.push_str(&format!("call \"{}\" %*\r\n", p.display())),
        None => {
            s.push_str("set \"REAL=\"\r\nfor /f \"delims=\" %%i in ('where codex.cmd codex.exe 2^>nul ^| findstr /v /i /c:\".codex-proxy\"') do if not defined REAL set \"REAL=%%i\"\r\n");
            s.push_str("if not defined REAL (\r\n  echo Codex CLI не найден. Установите его: npm i -g @openai/codex 1>&2\r\n  exit /b 1\r\n)\r\ncall \"%REAL%\" %*\r\n");
        }
    }
    s.push_str("exit /b %ERRORLEVEL%\r\n");
    // cmd.exe читает .cmd в кодировке OEM (для русской Windows это CP866)
    let (bytes, _, _) = encoding_rs::IBM866.encode(&s);
    std::fs::write(dir.join("codex.cmd"), bytes).map_err(|e| format!("Не удалось создать обёртку: {e}"))?;
    Ok(real)
}

pub fn set_codex_cli(on: bool, port: u16) -> Result<Option<String>, String> {
    if on {
        let real = write_codex_wrapper(port)?;
        user_path_prepend(&codex_wrapper_dir(), true)?;
        Ok(real.is_none().then(|| "Обёртка codex установлена, но сам Codex CLI не найден. Установите его: npm i -g @openai/codex".into()))
    } else {
        user_path_prepend(&codex_wrapper_dir(), false)?;
        // обёртка лежит в собственной папке AIRoute; чужие файлы рядом не трогаем
        let w = codex_wrapper_dir().join("codex.cmd");
        match std::fs::remove_file(&w) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("не удалось удалить {}: {e}", w.display())),
            _ => Ok(None),
        }
    }
}

/// Добавляет папку в начало PATH пользователя или убирает её. Остальные записи PATH не трогает,
/// включая пустые и порядок, и не пишет реестр, если менять нечего.
pub fn user_path_prepend(dir: &Path, add: bool) -> Result<(), String> {
    let cur = platform::get_user_path();
    let nv = path_with(&cur, dir, add);
    if nv == cur {
        return Ok(());
    }
    platform::set_user_path(&nv)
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
