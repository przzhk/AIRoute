//! Claude Code, Antigravity и Codex CLI: прописываем им адрес релея.

use crate::config::{app_dir, home_dir, relay_url, NO_PROXY_LIST};
use crate::platform;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

fn backup_file(path: &Path, dir: &Path) -> Result<(), String> {
    match std::fs::read(path) {
        Ok(b) => {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            let name = format!("{stem}-{}{ext}", chrono::Local::now().format("%Y%m%d-%H%M%S"));
            std::fs::write(dir.join(name), b).map_err(|e| e.to_string())
        }
        Err(_) => Ok(()),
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
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("airoute-tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(m).unwrap() + "\n").map_err(|e| format!("не удалось записать {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn is_ours(v: Option<&Value>) -> bool {
    v.and_then(|v| v.as_str()).is_some_and(|s| s.starts_with("http://127.0.0.1:"))
}

// ---------- Claude Code ----------

pub fn claude_settings_path() -> PathBuf {
    home_dir().join(".claude").join("settings.json")
}

pub fn set_claude_code(on: bool, port: u16) -> Result<(), String> {
    let path = claude_settings_path();
    let mut m = read_obj(&path, false)?;
    let mut env = m.get("env").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let url = relay_url(port);
    let mut changed = false;
    if on {
        for (k, v) in [("HTTPS_PROXY", url.as_str()), ("HTTP_PROXY", url.as_str()), ("NO_PROXY", NO_PROXY_LIST)] {
            if env.get(k).and_then(|x| x.as_str()) != Some(v) {
                env.insert(k.into(), Value::String(v.into()));
                changed = true;
            }
        }
    } else {
        for k in ["HTTPS_PROXY", "HTTP_PROXY"] {
            if is_ours(env.get(k)) {
                env.remove(k);
                changed = true;
            }
        }
        if env.get("NO_PROXY").and_then(|v| v.as_str()) == Some(NO_PROXY_LIST) && !env.contains_key("HTTPS_PROXY") {
            env.remove("NO_PROXY");
            changed = true;
        }
    }
    if !changed {
        return Ok(());
    }
    backup_file(&path, &home_dir().join(".claude").join("proxy-backups"))?;
    if env.is_empty() {
        m.remove("env");
    } else {
        m.insert("env".into(), Value::Object(env));
    }
    write_obj(&path, &m)
}

// ---------- Antigravity ----------

pub fn antigravity_settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join(".config"));
    base.join("Antigravity").join("User").join("settings.json")
}

pub fn antigravity_installed() -> bool {
    antigravity_settings_path().parent().and_then(|p| p.parent()).is_some_and(|p| p.exists())
}

pub fn set_antigravity(on: bool, port: u16) -> Result<(), String> {
    if !antigravity_installed() {
        return if on { Err("Antigravity не найден на этом компьютере".into()) } else { Ok(()) };
    }
    let path = antigravity_settings_path();
    let mut m = read_obj(&path, true)?;
    let url = relay_url(port);
    let mut changed = false;
    if on {
        if m.get("http.proxy").and_then(|v| v.as_str()) != Some(url.as_str()) {
            m.insert("http.proxy".into(), Value::String(url));
            changed = true;
        }
        if m.get("http.proxySupport").and_then(|v| v.as_str()) != Some("override") {
            m.insert("http.proxySupport".into(), Value::String("override".into()));
            changed = true;
        }
    } else if is_ours(m.get("http.proxy")) {
        m.remove("http.proxy");
        if m.get("http.proxySupport").and_then(|v| v.as_str()) == Some("override") {
            m.remove("http.proxySupport");
        }
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    backup_file(&path, &app_dir().join("backups"))?;
    write_obj(&path, &m)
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
        user_path_prepend(&codex_wrapper_dir(), false).map(|_| None)
    }
}

pub fn user_path_prepend(dir: &Path, add: bool) -> Result<(), String> {
    let cur = platform::get_user_path();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut keep: Vec<String> = cur.split(sep).filter(|d| !d.is_empty() && !same_dir(d, dir)).map(String::from).collect();
    if add {
        keep.insert(0, dir.to_string_lossy().into_owned());
    }
    let nv = keep.join(sep);
    if nv == cur {
        return Ok(());
    }
    platform::set_user_path(&nv)
}
