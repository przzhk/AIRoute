//! Запуск sing-box для прокси vless://: локальный SOCKS на 127.0.0.1.
//!
//! Конфигурация с учётными данными VLESS лежит на диске только пока sing-box её читает:
//! после того как SOCKS-порт ответил (или запуск не удался), файл удаляется.
//! Порт попадает в рабочую карту только после проверки, что на нём отвечает именно наш SOCKS.
//! Запуск идёт в отдельном потоке и не держит окно.

use crate::config::{app_dir, ProxyEntry};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type Ports = Arc<Mutex<HashMap<String, u16>>>;
pub type LogFn = Arc<dyn Fn(String) + Send + Sync>;

/// Сколько раз пробовать новый порт, если запуск не удался.
const ATTEMPTS: usize = 3;
/// Сколько ждать готовности SOCKS после запуска.
const READY_TIMEOUT: Duration = Duration::from_secs(8);

struct Run {
    /// None — процесс ещё запускается.
    child: Option<Child>,
    /// Ссылка vless, с которой запущен процесс (чтобы заметить изменение).
    link: String,
    /// Номер запуска: устаревший поток запуска не запишет свой результат.
    gen: u64,
}

struct Inner {
    bin: Option<PathBuf>,
    dir: PathBuf,
    runs: Mutex<HashMap<String, Run>>,
    gen: Mutex<u64>,
    log: Mutex<Option<LogFn>>,
    pick_port: Mutex<Box<dyn FnMut() -> Result<u16, String> + Send>>,
}

pub struct SingBox {
    pub bin: Option<PathBuf>,
    inner: Arc<Inner>,
}

fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("не удалось найти свободный порт: {e}"))
}

/// Свои файлы в каталоге sing-box: «<12 шестнадцатеричных символов>.json|.log».
fn is_own_file(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    (ext == "json" || ext == "log") && !stem.is_empty() && stem.len() <= 32 && stem.chars().all(|c| c.is_ascii_hexdigit() || c == '-' || c == '_')
}

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-' || c == '_')
}

impl SingBox {
    pub fn new(bin: Option<PathBuf>) -> Self {
        Self::with_dir(bin, app_dir().join("sing-box"))
    }

    pub fn with_dir(bin: Option<PathBuf>, dir: PathBuf) -> Self {
        SingBox {
            bin: bin.clone(),
            inner: Arc::new(Inner {
                bin,
                dir,
                runs: Default::default(),
                gen: Mutex::new(0),
                log: Mutex::new(None),
                pick_port: Mutex::new(Box::new(free_port)),
            }),
        }
    }

    /// Куда писать сообщения о запуске (журнал программы).
    pub fn set_log(&self, f: LogFn) {
        *self.inner.log.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// Для тестов: как выбирать порт.
    pub fn set_port_picker(&self, f: impl FnMut() -> Result<u16, String> + Send + 'static) {
        *self.inner.pick_port.lock().unwrap_or_else(|e| e.into_inner()) = Box::new(f);
    }

    pub fn dir(&self) -> &Path {
        &self.inner.dir
    }

    /// Удаляет свои файлы, оставшиеся после аварийного завершения. Чужие файлы не трогает.
    pub fn cleanup_stale(&self) {
        let runs = self.inner.runs.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(rd) = std::fs::read_dir(&self.inner.dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or("");
            if is_own_file(&name) && !runs.contains_key(stem) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }

    /// Запускает sing-box для всех vless-прокси и останавливает лишние.
    /// Возвращает ошибки, известные сразу; ошибки запуска пишутся в журнал.
    pub fn sync(&self, entries: &[ProxyEntry], ports: &Ports) -> Vec<String> {
        let mut errs = vec![];
        let wanted: HashMap<&str, &ProxyEntry> = entries.iter().filter(|e| e.proxy.scheme == "vless").map(|e| (e.id.as_str(), e)).collect();
        let mut runs = self.inner.runs.lock().unwrap_or_else(|e| e.into_inner());
        let ids: Vec<String> = runs.keys().cloned().collect();
        for id in ids {
            let keep = wanted.get(id.as_str()).is_some_and(|e| runs.get(&id).is_some_and(|r| r.link == e.proxy.pass));
            let dead = runs.get_mut(&id).is_some_and(|r| r.child.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some()));
            if !keep || dead {
                if let Some(r) = runs.remove(&id) {
                    stop_child(r.child);
                }
                ports.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                remove_files(&self.inner.dir, &id);
            }
        }
        for (id, e) in wanted {
            if runs.contains_key(id) {
                continue;
            }
            if !safe_id(id) {
                errs.push(format!("{}: неподходящий идентификатор прокси", e.name));
                continue;
            }
            if e.proxy.pass.is_empty() {
                errs.push(format!("{}: нет ссылки vless — добавьте прокси заново", e.name));
                continue;
            }
            if self.inner.bin.is_none() {
                errs.push("sing-box не найден рядом с программой".into());
                continue;
            }
            let v = match crate::vless::parse_vless(&e.proxy.pass) {
                Ok(v) => v,
                Err(err) => {
                    errs.push(format!("{}: {err}", e.name));
                    continue;
                }
            };
            let gen = {
                let mut g = self.inner.gen.lock().unwrap_or_else(|e| e.into_inner());
                *g += 1;
                *g
            };
            runs.insert(id.to_string(), Run { child: None, link: e.proxy.pass.clone(), gen });
            let inner = self.inner.clone();
            let ports = ports.clone();
            let id = id.to_string();
            let name = e.name.clone();
            std::thread::spawn(move || start(inner, id, name, v, gen, ports));
        }
        errs
    }

    /// Ждёт, пока прокси с этим id будет готов (для тестов и проверки).
    pub fn wait_ready(&self, id: &str, ports: &Ports, timeout: Duration) -> Option<u16> {
        let t = Instant::now();
        while t.elapsed() < timeout {
            if let Some(p) = ports.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
                return Some(*p);
            }
            if !self.inner.runs.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Сколько процессов sing-box сейчас запущено или запускается.
    pub fn running(&self) -> usize {
        self.inner.runs.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn stop_all(&self) {
        let drained: Vec<(String, Run)> = self.inner.runs.lock().unwrap_or_else(|e| e.into_inner()).drain().collect();
        for (id, r) in drained {
            stop_child(r.child);
            remove_files(&self.inner.dir, &id);
        }
        self.cleanup_stale();
    }
}

impl Drop for SingBox {
    fn drop(&mut self) {
        if Arc::strong_count(&self.inner) == 1 {
            self.stop_all();
        }
    }
}

fn stop_child(c: Option<Child>) {
    if let Some(mut c) = c {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn remove_files(dir: &Path, id: &str) {
    for ext in ["json", "log"] {
        let p = dir.join(format!("{id}.{ext}"));
        if let Err(e) = std::fs::remove_file(&p) {
            if e.kind() != std::io::ErrorKind::NotFound {
                // файл может быть ещё открыт процессом; попробуем при следующей очистке
            }
        }
    }
}

fn log(inner: &Inner, s: String) {
    if let Some(f) = inner.log.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        f(s);
    }
}

/// Пишет конфигурацию так, чтобы её мог прочитать только текущий пользователь.
fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(data)?;
    f.sync_all()
}

/// Отвечает ли на порту SOCKS5 без пароля (так настроен вход sing-box).
fn socks_ready(port: u16) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
    if s.write_all(&[5, 1, 0]).is_err() {
        return false;
    }
    let mut b = [0u8; 2];
    s.read_exact(&mut b).is_ok() && b == [5, 0]
}

enum Outcome {
    Ready(Child, u16),
    /// Процесс завершился сам: (текст журнала, похоже на занятый порт).
    Exited(String, bool),
    Failed(String),
}

fn start(inner: Arc<Inner>, id: String, name: String, v: crate::vless::Vless, gen: u64, ports: Ports) {
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match try_start(&inner, &id, &v) {
            Outcome::Ready(child, port) => {
                let mut runs = inner.runs.lock().unwrap_or_else(|e| e.into_inner());
                match runs.get_mut(&id) {
                    Some(r) if r.gen == gen => {
                        r.child = Some(child);
                        ports.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), port);
                        drop(runs);
                        log(&inner, format!("sing-box для «{name}» запущен на 127.0.0.1:{port}"));
                    }
                    _ => {
                        // прокси удалили или изменили, пока шёл запуск
                        drop(runs);
                        stop_child(Some(child));
                        remove_files(&inner.dir, &id);
                    }
                }
                return;
            }
            Outcome::Exited(text, port_busy) => {
                last = text;
                if !port_busy {
                    break;
                }
                log(&inner, format!("sing-box для «{name}»: порт занят, пробую другой ({}/{ATTEMPTS})", attempt + 1));
            }
            Outcome::Failed(e) => {
                last = e;
                break;
            }
        }
    }
    let mut runs = inner.runs.lock().unwrap_or_else(|e| e.into_inner());
    if runs.get(&id).is_some_and(|r| r.gen == gen) {
        runs.remove(&id);
    }
    drop(runs);
    remove_files(&inner.dir, &id);
    log(&inner, format!("sing-box для «{name}» не запустился: {last}"));
}

fn try_start(inner: &Inner, id: &str, v: &crate::vless::Vless) -> Outcome {
    let Some(bin) = &inner.bin else { return Outcome::Failed("sing-box не найден рядом с программой".into()) };
    let port = match (inner.pick_port.lock().unwrap_or_else(|e| e.into_inner()))() {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(e),
    };
    if let Err(e) = std::fs::create_dir_all(&inner.dir) {
        return Outcome::Failed(format!("не удалось создать папку {}: {e}", inner.dir.display()));
    }
    let cfgp = inner.dir.join(format!("{id}.json"));
    let logp = inner.dir.join(format!("{id}.log"));
    let body = match serde_json::to_vec(&v.singbox_config(port)) {
        Ok(b) => b,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if let Err(e) = write_private(&cfgp, &body) {
        let _ = std::fs::remove_file(&cfgp);
        return Outcome::Failed(format!("не удалось записать временную настройку: {e}"));
    }
    let mut cmd = Command::new(bin);
    cmd.args(["run", "-c"]).arg(&cfgp).stdin(Stdio::null()).stdout(Stdio::null());
    match std::fs::File::create(&logp) {
        Ok(f) => cmd.stderr(f),
        Err(_) => cmd.stderr(Stdio::null()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&cfgp);
            return Outcome::Failed(format!("процесс не запустился: {e}"));
        }
    };
    let t = Instant::now();
    let out = loop {
        if let Ok(Some(st)) = child.try_wait() {
            let text = std::fs::read_to_string(&logp).unwrap_or_default();
            let busy = text.contains("address already in use") || text.contains("Only one usage of each socket address") || text.contains("bind:");
            let tail: String = text.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" ");
            break Outcome::Exited(format!("процесс завершился ({st}){}", if tail.is_empty() { String::new() } else { format!(": {tail}") }), busy);
        }
        if socks_ready(port) {
            break Outcome::Ready(child, port);
        }
        if t.elapsed() > READY_TIMEOUT {
            stop_child(Some(child));
            break Outcome::Failed(format!("SOCKS на порту {port} не ответил за {} с", READY_TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    // конфигурация уже прочитана (или запуск не удался) — на диске она больше не нужна
    let _ = std::fs::remove_file(&cfgp);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_file_names() {
        assert!(is_own_file("a1b2c3d4e5f6.json") && is_own_file("a1b2c3d4e5f6.log"));
        assert!(!is_own_file("settings.json") && !is_own_file("notes.txt") && !is_own_file("a1b2.json.bak"));
    }

    #[test]
    fn cleanup_keeps_foreign_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("abcdef012345.json"), b"{}").unwrap();
        std::fs::write(d.path().join("abcdef012345.log"), b"").unwrap();
        std::fs::write(d.path().join("readme.txt"), b"keep").unwrap();
        std::fs::write(d.path().join("other-app.json"), b"keep").unwrap();
        let sb = SingBox::with_dir(None, d.path().to_path_buf());
        sb.cleanup_stale();
        let mut left: Vec<String> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, vec!["other-app.json", "readme.txt"]);
    }

    #[test]
    fn empty_link_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let sb = SingBox::with_dir(Some("/nonexistent".into()), d.path().to_path_buf());
        let e = ProxyEntry {
            id: "abc123".into(),
            name: "VLESS".into(),
            proxy: crate::proxy::Proxy { scheme: "vless".into(), host: "h".into(), port: 1, user: String::new(), pass: String::new() },
        };
        let errs = sb.sync(&[e], &Default::default());
        assert!(errs[0].contains("нет ссылки"), "{errs:?}");
        assert_eq!(sb.running(), 0);
    }
}
