//! Реализация для Windows: реестр, WinINet, DPAPI, процессы.

use super::APPS;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

#[repr(C)]
struct DataBlob {
    cb: u32,
    pb: *mut u8,
}

#[repr(C)]
struct PerConnOption {
    option: u32,
    value: usize, // DWORD или указатель на строку (union, 8 байт)
}

#[repr(C)]
struct PerConnList {
    size: u32,
    connection: *const u16,
    count: u32,
    error: u32,
    options: *mut PerConnOption,
}

#[repr(C)]
struct ProcessEntry32W {
    size: u32,
    usage: u32,
    pid: u32,
    heap_id: usize,
    module_id: u32,
    threads: u32,
    parent: u32,
    pri: i32,
    flags: u32,
    exe: [u16; 260],
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(i: *const DataBlob, d: *const u16, e: *const DataBlob, r: *mut c_void, p: *mut c_void, f: u32, o: *mut DataBlob) -> i32;
    fn CryptUnprotectData(i: *const DataBlob, d: *mut *mut u16, e: *const DataBlob, r: *mut c_void, p: *mut c_void, f: u32, o: *mut DataBlob) -> i32;
}
#[link(name = "wininet")]
extern "system" {
    fn InternetSetOptionW(h: *mut c_void, opt: u32, buf: *mut c_void, len: u32) -> i32;
    fn InternetQueryOptionW(h: *mut c_void, opt: u32, buf: *mut c_void, len: *mut u32) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn SendMessageTimeoutW(h: isize, msg: u32, w: usize, l: isize, flags: u32, timeout: u32, res: *mut usize) -> isize;
}
#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(p: *mut c_void) -> *mut c_void;
    fn GlobalFree(p: *mut c_void) -> *mut c_void;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(h: isize, e: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(h: isize, e: *mut ProcessEntry32W) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn TerminateProcess(h: isize, code: u32) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn ExpandEnvironmentStringsW(src: *const u16, dst: *mut u16, size: u32) -> u32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

// ---------- DPAPI: пароли в config.json хранятся зашифрованными ----------

pub fn try_protect(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    let mut data = s.as_bytes().to_vec();
    let inp = DataBlob { cb: data.len() as u32, pb: data.as_mut_ptr() };
    let mut out = DataBlob { cb: 0, pb: std::ptr::null_mut() };
    unsafe {
        if CryptProtectData(&inp, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 1, &mut out) == 0 {
            return Err(format!("Windows не защитила данные DPAPI: {}", std::io::Error::last_os_error()));
        }
        let v = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb as *mut c_void);
        Ok(format!("dpapi:{}", base64::engine::general_purpose::STANDARD.encode(v)))
    }
}

pub fn unprotect(s: &str) -> String {
    let Some(b64) = s.strip_prefix("dpapi:") else { return s.to_string() };
    let Ok(mut data) = base64::engine::general_purpose::STANDARD.decode(b64) else { return String::new() };
    let inp = DataBlob { cb: data.len() as u32, pb: data.as_mut_ptr() };
    let mut out = DataBlob { cb: 0, pb: std::ptr::null_mut() };
    unsafe {
        if CryptUnprotectData(&inp, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 1, &mut out) == 0 {
            return String::new();
        }
        let v = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb as *mut c_void);
        String::from_utf8_lossy(&v).into_owned()
    }
}

// ---------- системный прокси (автонастройка) ----------

const OPT_PER_CONN: u32 = 75;
const OPT_SETTINGS_CHANGED: u32 = 39;
const OPT_REFRESH: u32 = 37;
const FLAG_DIRECT: u32 = 1;
const FLAG_AUTO_URL: u32 = 4;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct PerConn {
    flags: u32,
    server: String,
    bypass: String,
    url: String,
}

fn backup_path() -> std::path::PathBuf {
    crate::config::app_dir().join("network-before.json")
}

fn query_per_conn() -> Option<PerConn> {
    let mut opts = [1u32, 2, 3, 4].map(|o| PerConnOption { option: o, value: 0 });
    let mut l = PerConnList { size: std::mem::size_of::<PerConnList>() as u32, connection: std::ptr::null(), count: 4, error: 0, options: opts.as_mut_ptr() };
    let mut sz = l.size;
    unsafe {
        if InternetQueryOptionW(std::ptr::null_mut(), OPT_PER_CONN, &mut l as *mut _ as *mut c_void, &mut sz) == 0 {
            return None;
        }
        let s = |v: usize| {
            let r = from_wide(v as *const u16);
            if v != 0 {
                GlobalFree(v as *mut c_void);
            }
            r
        };
        Some(PerConn { flags: opts[0].value as u32, server: s(opts[1].value), bypass: s(opts[2].value), url: s(opts[3].value) })
    }
}

fn set_per_conn(p: &PerConn) -> Result<(), String> {
    let (server, bypass, url) = (wide(&p.server), wide(&p.bypass), wide(&p.url));
    let ptr = |w: &Vec<u16>, s: &str| if s.is_empty() { 0 } else { w.as_ptr() as usize };
    let mut opts = [
        PerConnOption { option: 1, value: p.flags as usize },
        PerConnOption { option: 2, value: ptr(&server, &p.server) },
        PerConnOption { option: 3, value: ptr(&bypass, &p.bypass) },
        PerConnOption { option: 4, value: ptr(&url, &p.url) },
    ];
    let mut l = PerConnList { size: std::mem::size_of::<PerConnList>() as u32, connection: std::ptr::null(), count: 4, error: 0, options: opts.as_mut_ptr() };
    unsafe {
        if InternetSetOptionW(std::ptr::null_mut(), OPT_PER_CONN, &mut l as *mut _ as *mut c_void, l.size) == 0 {
            return Err("Windows не приняла настройки прокси".into());
        }
        if InternetSetOptionW(std::ptr::null_mut(), OPT_SETTINGS_CHANGED, std::ptr::null_mut(), 0) == 0
            || InternetSetOptionW(std::ptr::null_mut(), OPT_REFRESH, std::ptr::null_mut(), 0) == 0
        {
            return Err("Windows приняла настройки прокси, но не обновила их у программ".into());
        }
    }
    // проверяем, что Windows действительно применила то, что просили
    let now = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows после изменения")?;
    if &now != p {
        return Err("Windows не применила настройки прокси".into());
    }
    Ok(())
}

/// Системный прокси Windows (настройки WinINet) как хранилище для учёта.
/// Значение — JSON всех четырёх параметров: флаги, сервер, исключения и адрес автонастройки.
pub struct PacStore;

impl crate::owned::Store for PacStore {
    fn ns(&self) -> String {
        "windows".into()
    }
    fn get(&self, _key: &str) -> Result<Option<String>, String> {
        let cur = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows")?;
        Ok(Some(serde_json::to_string(&cur).map_err(|e| e.to_string())?))
    }
    fn set(&self, _key: &str, v: Option<&str>) -> Result<(), String> {
        let p: PerConn = match v {
            Some(t) => serde_json::from_str(t).map_err(|e| format!("сохранённые настройки прокси Windows не читаются: {e}"))?,
            None => PerConn { flags: FLAG_DIRECT, ..Default::default() },
        };
        set_per_conn(&p)
    }
    fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
        let parse = |text: &str| serde_json::from_str::<PerConn>(text).map_err(|e| e.to_string());
        let mut prior = parse(original.as_deref().ok_or("Нет резервной копии PAC")?)?;
        let now = parse(cur.ok_or("Нет текущих настроек PAC")?)?;
        let ours = parse(applied)?;
        // Адрес и флаги меняет AIRoute, остальные поля принадлежат пользователю.
        prior.server = now.server;
        prior.bypass = now.bypass;
        let changed = now.flags ^ ours.flags;
        prior.flags = (prior.flags & !changed) | (now.flags & changed);
        serde_json::to_string(&prior).map(Some).map_err(|e| e.to_string())
    }
    /// Наше — если включена автонастройка именно с адресом, который поставил AIRoute.
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        let (Some(cur), Ok(a)) = (cur.and_then(|c| serde_json::from_str::<PerConn>(c).ok()), serde_json::from_str::<PerConn>(applied)) else { return false };
        cur.url == a.url
    }
}

fn pac_url_prefix(port: u16) -> String {
    format!("http://127.0.0.1:{port}/proxy.pac")
}

fn matches_pac(url: &str, port: u16) -> bool {
    url.strip_prefix(&pac_url_prefix(port)).and_then(|tail| tail.strip_prefix("?v="))
        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
}

pub fn pac_active(port: u16) -> bool {
    query_per_conn().is_some_and(|p| p.flags & FLAG_AUTO_URL != 0 && matches_pac(&p.url, port))
}

/// Перенос из версий до 2.1.2: исходные настройки лежали в network-before.json.
/// Берём их, только если сейчас стоит автонастройка AIRoute с его же портом.
fn adopt_legacy(l: &crate::owned::Ledger, port: u16) -> Result<(), String> {
    if l.has(&PacStore, "pac")? {
        return Ok(());
    }
    let Some(cur) = query_per_conn() else { return Ok(()) };
    if cur.flags & FLAG_AUTO_URL == 0 || !matches_pac(&cur.url, port) {
        return Ok(());
    }
    let original = match std::fs::read(backup_path()) {
        Ok(b) => serde_json::from_slice::<PerConn>(&b).map_err(|e| format!("network-before.json повреждён: {e}. Настройки прокси Windows не трогаю."))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("не удалось прочитать network-before.json: {e}")),
    };
    let o = serde_json::to_string(&original).map_err(|e| e.to_string())?;
    let a = serde_json::to_string(&cur).map_err(|e| e.to_string())?;
    l.adopt(&PacStore, "pac", Some(&o), &a)?;
    let _ = std::fs::remove_file(backup_path());
    Ok(())
}

pub fn set_system_pac(on: bool, port: u16) -> Result<(), String> {
    let l = crate::owned::Ledger::standard();
    adopt_legacy(&l, port)?;
    if on {
        let cur = query_per_conn().ok_or("не удалось прочитать настройки прокси Windows")?;
        let url = format!("{}?v={}", pac_url_prefix(port), chrono::Utc::now().timestamp());
        let want = PerConn { flags: FLAG_DIRECT | FLAG_AUTO_URL, server: cur.server, bypass: cur.bypass, url };
        l.apply(&PacStore, "pac", &serde_json::to_string(&want).map_err(|e| e.to_string())?, false)
    } else {
        l.release(&PacStore, "pac").map(|_| ())
    }
}

pub fn restore_network(port: u16) -> Result<String, String> {
    let l = crate::owned::Ledger::standard();
    adopt_legacy(&l, port)?;
    Ok(match l.release(&PacStore, "pac")? {
        crate::owned::Released::Restored => "Прежние настройки прокси Windows возвращены.".into(),
        crate::owned::Released::KeptUserValue => "Настройки прокси Windows поменяли после AIRoute — оставил их как есть.".into(),
        crate::owned::Released::NotOurs => "AIRoute не менял настройки прокси Windows.".into(),
    })
}

pub fn system_pac_state() -> bool {
    query_per_conn().is_some_and(|c| c.flags & FLAG_AUTO_URL != 0 && c.url.starts_with("http://127.0.0.1:") && c.url.contains("/proxy.pac"))
}

// ---------- переменные окружения пользователя ----------

pub fn get_user_env(n: &str) -> String {
    RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment").and_then(|k| k.get_value::<String, _>(n)).unwrap_or_default()
}

/// Переменная пользователя: None — её нет (а не пустая строка).
pub fn get_user_env_opt(n: &str) -> Result<Option<String>, String> {
    let k = match RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
        Ok(k) => k,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("не удалось прочитать переменные окружения: {e}")),
    };
    match k.get_raw_value(n) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("не удалось прочитать {n}: {e}")),
        Ok(v) => {
            let u: Vec<u16> = v.bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let s = String::from_utf16_lossy(&u);
            Ok(Some(s.trim_end_matches('\0').to_string()))
        }
    }
}

/// Записать переменную пользователя или удалить её (None). Пустая строка записывается как пустая.
pub fn set_user_env_opt(n: &str, v: Option<&str>) -> Result<(), String> {
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment").map_err(|e| e.to_string())?;
    let r = match v {
        None => match k.delete_value(n) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            x => x,
        },
        Some(v) => k.set_value(n, &v.to_string()),
    };
    broadcast_env();
    r.map_err(|e| format!("не удалось записать {n}: {e}"))
}

fn broadcast_env() {
    let w = wide("Environment");
    let mut r = 0usize;
    unsafe {
        SendMessageTimeoutW(0xffff, 0x001A, 0, w.as_ptr() as isize, 2, 3000, &mut r);
    }
}

pub fn set_user_env(n: &str, v: &str) -> Result<(), String> {
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey("Environment").map_err(|e| e.to_string())?;
    let r = if v.is_empty() {
        match k.delete_value(n) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            x => x,
        }
    } else if n.eq_ignore_ascii_case("Path") {
        let mut wv: Vec<u8> = Vec::new();
        for u in v.encode_utf16().chain(std::iter::once(0)) {
            wv.extend_from_slice(&u.to_le_bytes());
        }
        k.set_raw_value(n, &winreg::RegValue { bytes: wv, vtype: REG_EXPAND_SZ })
    } else {
        k.set_value(n, &v.to_string())
    };
    broadcast_env();
    r.map_err(|e| e.to_string())
}

pub fn get_user_path() -> String {
    get_user_env("Path")
}
pub fn set_user_path(v: &str) -> Result<(), String> {
    set_user_env("Path", v)
}

pub fn expand_vars(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let w = wide(s);
    let mut buf = vec![0u16; 4096];
    unsafe {
        let n = ExpandEnvironmentStringsW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32);
        if n == 0 || n as usize > buf.len() {
            return s.to_string();
        }
        from_wide(buf.as_ptr())
    }
}

pub fn open_path(p: &Path) {
    let _ = Command::new("explorer.exe").arg(p).spawn();
}

// ---------- процессы ----------

struct Proc {
    pid: u32,
    path: String,
}

/// Один снимок всех процессов: номер и имя файла.
fn snapshot() -> Vec<(u32, String)> {
    let mut out = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(2, 0);
        if snap == -1 {
            return out;
        }
        let mut e: ProcessEntry32W = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            out.push((e.pid, from_wide(e.exe.as_ptr())));
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// Полный путь к exe процесса; пусто, если Windows не разрешает его узнать.
fn image_path(pid: u32) -> String {
    let mut path = String::new();
    unsafe {
        let h = OpenProcess(0x1000, 0, pid);
        if h != 0 {
            let mut buf = vec![0u16; 1024];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0 {
                path = String::from_utf16_lossy(&buf[..n as usize]);
            }
            CloseHandle(h);
        }
    }
    path
}

fn find_procs(exe: &str) -> Vec<Proc> {
    snapshot().into_iter().filter(|(_, name)| name.eq_ignore_ascii_case(exe)).map(|(pid, _)| Proc { pid, path: image_path(pid) }).collect()
}

fn kill(ps: &[Proc]) {
    for p in ps {
        unsafe {
            let h = OpenProcess(0x0001 | 0x0010_0000, 0, p.pid);
            if h != 0 {
                TerminateProcess(h, 0);
                WaitForSingleObject(h, 3000);
                CloseHandle(h);
            }
        }
    }
}

/// Ждёт, пока закроются другие копии этого же exe, а не успевшие за wait завершает.
/// true — все закрылись сами.
pub fn wait_own_copies(wait: std::time::Duration) -> bool {
    let Ok(me) = std::env::current_exe() else { return true };
    let name = me.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mine = me.to_string_lossy().into_owned();
    let others = || -> Vec<Proc> {
        find_procs(&name).into_iter().filter(|p| p.pid != std::process::id() && p.path.eq_ignore_ascii_case(&mine)).collect()
    };
    let t = std::time::Instant::now();
    loop {
        let left = others();
        if left.is_empty() {
            return true;
        }
        if t.elapsed() >= wait {
            kill(&left);
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Все процессы программы, под любым из её имён.
fn procs_of(app: &super::KnownApp) -> Vec<Proc> {
    app.exes.iter().flat_map(|e| find_procs(e)).collect()
}

pub fn app_running(id: &str) -> bool {
    running_apps().contains(id)
}

/// Какие из известных программ сейчас запущены.
pub fn running_apps() -> std::collections::HashSet<&'static str> {
    let snap = snapshot();
    let runs = |exe: &str| snap.iter().any(|(_, name)| name.eq_ignore_ascii_case(exe));
    APPS.iter().filter(|a| a.exes.iter().any(|e| runs(e))).map(|a| a.id).collect()
}

pub fn restart_app(id: &str) -> Result<String, String> {
    let app = APPS.iter().find(|a| a.id == id).ok_or("Неизвестная программа")?;
    let ps = procs_of(app);
    if ps.is_empty() {
        return Ok(format!("{} не запущена. Откройте её — она сразу пойдёт через прокси.", app.name));
    }
    let mut path = ps.iter().find(|p| !p.path.is_empty()).map(|p| p.path.clone()).unwrap_or_default();
    if !app.stub.is_empty() {
        let st = expand_vars(app.stub);
        if Path::new(&st).is_file() {
            path = st;
        }
    }
    kill(&ps);
    if !procs_of(app).is_empty() {
        return Err("Не удалось закрыть программу. Закройте её вручную и откройте снова.".into());
    }
    std::thread::sleep(std::time::Duration::from_millis(1200));
    if !path.is_empty() && !path.to_lowercase().contains("\\windowsapps\\") {
        let dir = Path::new(&path).parent().map(|p| p.to_path_buf()).unwrap_or_default();
        if Command::new(&path).current_dir(dir).creation_flags(DETACHED_PROCESS).spawn().is_ok() {
            return Ok(format!("{} перезапущена.", app.name));
        }
    }
    let ps1 = format!(
        "$a = Get-StartApps | Where-Object {{ $_.Name -like '{}*' }} | Sort-Object {{ $_.Name.Length }} | Select-Object -First 1; if ($a) {{ Start-Process (\"shell:AppsFolder\\\" + $a.AppID); exit 0 }} else {{ exit 1 }}",
        app.start_name
    );
    let ok = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps1])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(format!("{} перезапущена.", app.name))
    } else {
        Ok(format!("{} закрыта. Откройте её снова вручную.", app.name))
    }
}

// ---------- настоящие значки программ ----------

#[repr(C)]
struct IconInfo {
    f_icon: i32,
    x: u32,
    y: u32,
    mask: isize,
    color: isize,
}

#[repr(C)]
struct Bitmap {
    ty: i32,
    width: i32,
    height: i32,
    width_bytes: i32,
    planes: u16,
    bits_pixel: u16,
    bits: *mut c_void,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    xppm: i32,
    yppm: i32,
    clr_used: u32,
    clr_important: u32,
}

#[link(name = "user32")]
extern "system" {
    fn PrivateExtractIconsW(file: *const u16, index: i32, cx: i32, cy: i32, icons: *mut isize, ids: *mut u32, n: u32, flags: u32) -> u32;
    fn GetIconInfo(icon: isize, info: *mut IconInfo) -> i32;
    fn DestroyIcon(icon: isize) -> i32;
    fn GetDC(h: isize) -> isize;
    fn ReleaseDC(h: isize, dc: isize) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetObjectW(h: isize, size: i32, out: *mut c_void) -> i32;
    fn GetDIBits(dc: isize, bm: isize, start: u32, lines: u32, bits: *mut c_void, info: *mut c_void, usage: u32) -> i32;
    fn DeleteObject(h: isize) -> i32;
}

/// Читает картинку битмапа как RGBA сверху вниз.
unsafe fn bitmap_rgba(dc: isize, bm: isize, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut info = vec![0u8; 64];
    let hdr = BitmapInfoHeader { size: 40, width: w, height: -h, planes: 1, bit_count: 32, compression: 0, size_image: 0, xppm: 0, yppm: 0, clr_used: 0, clr_important: 0 };
    std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, info.as_mut_ptr(), 40);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    if GetDIBits(dc, bm, 0, h as u32, buf.as_mut_ptr() as *mut c_void, info.as_mut_ptr() as *mut c_void, 0) == 0 {
        return None;
    }
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2); // BGRA -> RGBA
    }
    Some(buf)
}

fn icon_to_png(icon: isize) -> Option<Vec<u8>> {
    unsafe {
        let mut ii: IconInfo = std::mem::zeroed();
        if GetIconInfo(icon, &mut ii) == 0 {
            return None;
        }
        let cleanup = |ii: &IconInfo| {
            if ii.color != 0 {
                DeleteObject(ii.color);
            }
            if ii.mask != 0 {
                DeleteObject(ii.mask);
            }
        };
        if ii.color == 0 {
            cleanup(&ii);
            return None;
        }
        let mut bm: Bitmap = std::mem::zeroed();
        if GetObjectW(ii.color, std::mem::size_of::<Bitmap>() as i32, &mut bm as *mut _ as *mut c_void) == 0 || bm.width <= 0 || bm.height <= 0 {
            cleanup(&ii);
            return None;
        }
        let (w, h) = (bm.width, bm.height);
        let dc = GetDC(0);
        let mut rgba = bitmap_rgba(dc, ii.color, w, h);
        // старые значки без альфа-канала: прозрачность берём из маски
        if let Some(px) = rgba.as_mut() {
            if px.chunks_exact(4).all(|p| p[3] == 0) {
                if let Some(mask) = bitmap_rgba(dc, ii.mask, w, h) {
                    for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                        p[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                }
            }
        }
        ReleaseDC(0, dc);
        cleanup(&ii);
        let px = rgba?;
        if px.chunks_exact(4).all(|p| p[3] == 0) {
            return None;
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().ok()?;
            wr.write_image_data(&px).ok()?;
        }
        Some(out)
    }
}

/// Значок exe (или ico) в размере 256×256, PNG.
pub fn extract_icon_png(path: &str) -> Option<Vec<u8>> {
    let (file, index) = match path.rsplit_once(',') {
        Some((f, i)) if i.trim().parse::<i32>().is_ok() => (f.trim().trim_matches('"').to_string(), i.trim().parse::<i32>().unwrap()),
        _ => (path.trim().trim_matches('"').to_string(), 0),
    };
    let file = expand_vars(&file);
    if !Path::new(&file).is_file() {
        return None;
    }
    let w = wide(&file);
    for size in [256, 128, 64, 48] {
        let mut icon: isize = 0;
        let mut id: u32 = 0;
        let n = unsafe { PrivateExtractIconsW(w.as_ptr(), index, size, size, &mut icon, &mut id, 1, 0) };
        if n >= 1 && n != u32::MAX && icon != 0 {
            let png = icon_to_png(icon);
            unsafe { DestroyIcon(icon) };
            if png.is_some() {
                return png;
            }
        }
    }
    None
}

/// Где искать exe программы: запущенный процесс, известные папки, записи об установке.
fn candidate_paths(app: &super::KnownApp) -> Vec<String> {
    let mut v: Vec<String> = procs_of(app).into_iter().map(|p| p.path).filter(|p| !p.is_empty()).collect();
    if !app.stub.is_empty() {
        v.push(expand_vars(app.stub));
    }
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let exe = app.exes[0];
    let stem = exe.trim_end_matches(".exe");
    for dir in [format!(r"{local}\Programs\{stem}"), format!(r"{local}\Programs\{}", stem.to_lowercase()), format!(r"{local}\{stem}"), format!(r"C:\Program Files\{stem}")] {
        v.push(format!(r"{dir}\{exe}"));
    }
    // записи об установке (Программы и компоненты)
    for (root, path) in [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(k) = RegKey::predef(root).open_subkey(path) else { continue };
        for name in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey(&name) else { continue };
            let dn: String = sk.get_value("DisplayName").unwrap_or_default();
            if !dn.to_lowercase().starts_with(&app.start_name.to_lowercase()) {
                continue;
            }
            if let Ok(icon) = sk.get_value::<String, _>("DisplayIcon") {
                v.push(icon);
            }
            if let Ok(loc) = sk.get_value::<String, _>("InstallLocation") {
                v.push(format!(r"{}\{}", loc.trim_end_matches('\\'), exe));
            }
        }
    }
    v
}

/// Логотип программы из Microsoft Store (MSIX): берём самую крупную картинку из её Assets.
fn appx_logo(app: &super::KnownApp) -> Option<Vec<u8>> {
    app.appx.iter().find_map(|pat| appx_logo_for(pat))
}

fn appx_logo_for(pat: &str) -> Option<Vec<u8>> {
    let ps = format!(
        "$p = Get-AppxPackage | Where-Object {{ $_.Name -like '*{pat}*' -and -not $_.IsFramework }} | Sort-Object {{ $_.Name.Length }} | Select-Object -First 1; if ($p) {{ $p.InstallLocation }}"
    );
    let out = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &ps]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let loc = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if loc.is_empty() {
        return None;
    }
    let manifest = std::fs::read_to_string(Path::new(&loc).join("AppxManifest.xml")).ok()?;
    let mut rel = None;
    for attr in ["Square150x150Logo=\"", "Square44x44Logo=\"", "<Logo>"] {
        if let Some(i) = manifest.find(attr) {
            let rest = &manifest[i + attr.len()..];
            let end = rest.find(['"', '<']).unwrap_or(0);
            rel = Some(rest[..end].to_string());
            break;
        }
    }
    let rel = rel?;
    let full = Path::new(&loc).join(&rel);
    let dir = full.parent()?;
    let stem = full.file_stem()?.to_string_lossy().to_string();
    let mut best: Option<(u32, std::path::PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if !n.starts_with(&stem) || !n.ends_with(".png") {
            continue;
        }
        let score = if let Some(i) = n.find("targetsize-") {
            n[i + 11..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0) * 4 + if n.contains("unplated") { 2 } else { 0 }
        } else if let Some(i) = n.find("scale-") {
            n[i + 6..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse::<u32>().unwrap_or(100) * 3 / 2
        } else {
            100
        };
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, e.path()));
        }
    }
    std::fs::read(best?.1).ok()
}

/// Настоящий значок программы (PNG) или None, если программа не найдена.
pub fn app_icon_png(id: &str) -> Option<Vec<u8>> {
    let app = APPS.iter().find(|a| a.id == id)?;
    for p in candidate_paths(app) {
        if let Some(png) = extract_icon_png(&p) {
            return Some(png);
        }
    }
    appx_logo(app)
}

/// Существующий exe программы из строки кандидата («путь» или «путь,номер значка»).
/// Деинсталляторы и файлы из WindowsApps не подходят: их нельзя запустить напрямую.
fn launchable(raw: &str) -> Option<std::path::PathBuf> {
    let p = raw.rsplit_once(',').filter(|(_, i)| i.trim().parse::<i32>().is_ok()).map_or(raw, |(f, _)| f);
    let p = expand_vars(p.trim().trim_matches('"'));
    let low = p.to_lowercase();
    (low.ends_with(".exe") && !low.contains("\\windowsapps\\") && !low.contains("unins") && Path::new(&p).is_file()).then(|| p.into())
}

/// Какие программы есть на компьютере. Ярлыкам в «Пуске» не верим: они остаются и после удаления.
pub fn installed_apps() -> std::collections::HashMap<String, bool> {
    let ps = "Get-AppxPackage | Where-Object { -not $_.IsFramework } | ForEach-Object { $_.Name }";
    let packages = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
        .unwrap_or_default();
    APPS.iter()
        .map(|a| {
            let store = || a.appx.iter().any(|part| packages.lines().any(|name| name.contains(&part.to_lowercase())));
            let found = !procs_of(a).is_empty() || candidate_paths(a).iter().any(|p| launchable(p).is_some()) || store();
            (a.id.to_string(), found)
        })
        .collect()
}

/// Открывает программу: её exe, если он найден, иначе через меню «Пуск».
pub fn launch_app(id: &str) -> Result<String, String> {
    let app = APPS.iter().find(|a| a.id == id).ok_or("Неизвестная программа")?;
    if app_running(id) {
        return Ok(format!("{} уже запущена.", app.name));
    }
    for p in candidate_paths(app) {
        if let Some(p) = launchable(&p) {
            let dir = p.parent().map(|d| d.to_path_buf()).unwrap_or_default();
            if Command::new(&p).current_dir(dir).creation_flags(DETACHED_PROCESS).spawn().is_ok() {
                return Ok(format!("{} запускается.", app.name));
            }
        }
    }
    let ps1 = format!(
        "$a = Get-StartApps | Where-Object {{ $_.Name -like '{}*' }} | Sort-Object {{ $_.Name.Length }} | Select-Object -First 1; if ($a) {{ Start-Process (\"shell:AppsFolder\\\" + $a.AppID); exit 0 }} else {{ exit 1 }}",
        app.start_name
    );
    let ok = Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &ps1]).creation_flags(CREATE_NO_WINDOW).status().is_ok_and(|s| s.success());
    if ok {
        Ok(format!("{} запускается.", app.name))
    } else {
        Err(format!("{} не нашлась на этом компьютере.", app.name))
    }
}

#[cfg(test)]
mod pac_tests {
    use super::*;

    #[test]
    fn launchable_needs_a_real_exe() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("Cursor.exe");
        assert!(launchable(exe.to_str().unwrap()).is_none(), "ярлык на удалённую программу");
        for n in ["Cursor.exe", "unins000.exe", "app.ico"] {
            std::fs::write(d.path().join(n), b"x").unwrap();
        }
        assert_eq!(launchable(&format!("\"{}\",0", exe.display())), Some(exe));
        assert!(launchable(d.path().join("unins000.exe").to_str().unwrap()).is_none());
        assert!(launchable(d.path().join("app.ico").to_str().unwrap()).is_none());
    }

    #[test]
    fn installed_apps_lists_every_known_app() {
        let m = installed_apps();
        println!("{m:?}");
        assert!(APPS.iter().all(|a| m.contains_key(a.id)));
    }
    use crate::owned::Store;

    #[test]
    fn merge_independent_windows_changes() {
        let original = r#"{"flags":8,"server":"old","bypass":"old","url":"prior"}"#;
        let current = r#"{"flags":7,"server":"new","bypass":"new","url":"our"}"#;
        let applied = r#"{"flags":5,"server":"old","bypass":"old","url":"our"}"#;
        let value = PacStore.restore_value(Some(original.to_owned()), Some(current), applied).unwrap().unwrap();
        let result: PerConn = serde_json::from_str(&value).unwrap();
        assert_eq!(result, PerConn {flags: 10, server: "new".into(), bypass: "new".into(), url: "prior".into()});
    }

    #[test]
    fn reapply_failure_then_restart_restores_only_owned_pac_fields() {
        use crate::owned::{Ledger, Released};
        use std::cell::RefCell;
        struct MockPac(RefCell<String>);
        impl Store for MockPac {
            fn ns(&self) -> String { PacStore.ns() }
            fn get(&self, _: &str) -> Result<Option<String>, String> { Ok(Some(self.0.borrow().clone())) }
            fn set(&self, _: &str, v: Option<&str>) -> Result<(), String> {
                let text = v.unwrap();
                if text.contains("failed") { return Err("WinINet отказал".into()); }
                self.0.replace(text.to_string());
                Ok(())
            }
            fn owns(&self, key: &str, cur: Option<&str>, applied: &str) -> bool {
                PacStore.owns(key, cur, applied)
            }
            fn restore_value(&self, original: Option<String>, cur: Option<&str>, applied: &str) -> Result<Option<String>, String> {
                PacStore.restore_value(original, cur, applied)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let ledger = Ledger::at(dir.path().join("owned.json"));
        let state = MockPac(RefCell::new(r#"{"flags":8,"server":"old","bypass":"old","url":"prior"}"#.into()));
        ledger.apply(&state, "pac", r#"{"flags":5,"server":"old","bypass":"old","url":"ours"}"#, false).unwrap();
        state.0.replace(r#"{"flags":7,"server":"edited","bypass":"edited","url":"ours"}"#.into());
        assert!(ledger.apply(&state, "pac", r#"{"flags":5,"server":"edited","bypass":"edited","url":"failed"}"#, false).is_err());
        let reopened = Ledger::at(ledger.path());
        assert_eq!(reopened.release(&state, "pac").unwrap(), Released::Restored);
        let result: PerConn = serde_json::from_str(&state.0.borrow()).unwrap();
        assert_eq!(result, PerConn { flags: 10, server: "edited".into(), bypass: "edited".into(), url: "prior".into() });
    }

    #[test]
    fn match_only_exact_versioned_pac() {
        assert!(matches_pac("http://127.0.0.1:123/proxy.pac?v=42", 123));
        assert!(!matches_pac("http://127.0.0.1:123/proxy.pac", 123));
        assert!(!matches_pac("http://127.0.0.1:123/proxy.pac.other", 123));
    }
}
