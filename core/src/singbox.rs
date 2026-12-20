//! Запуск sing-box для прокси vless://: локальный SOCKS на 127.0.0.1.
//!
//! Конфигурация передаётся через stdin, без временных файлов.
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
    ports: Ports,
    port: Option<u16>,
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
    workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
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
    matches!(ext, "json" | "log") && stem.len() == 12 && stem.bytes().all(|b| b.is_ascii_hexdigit())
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
                workers: Default::default(),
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
            if !is_own_file(&name) || !name.ends_with(".json") || runs.contains_key(stem)
                || !e.file_type().is_ok_and(|ty| ty.is_file()) {
                continue;
            }
            // Одного совпадения имени недостаточно. Проверяем формат старого
            // профиля AIRoute. Отдельные логи неизвестного происхождения оставляем.
            let Some(v) = std::fs::read(e.path()).ok()
                .and_then(|data| serde_json::from_slice::<serde_json::Value>(&data).ok()) else { continue };
            let inbound = &v["inbounds"][0];
            let outbound = &v["outbounds"][0];
            if inbound["listen"] != "127.0.0.1" || inbound["type"] != "mixed" || inbound["tag"] != "in"
                || outbound["type"] != "vless" || outbound["tag"] != "proxy" || !outbound["uuid"].is_string() {
                continue;
            }
            for path in [e.path().with_extension("log"), e.path()] {
                if let Err(err) = std::fs::remove_file(&path) {
                    if err.kind() != std::io::ErrorKind::NotFound {
                        log(&self.inner, format!("Не удалось удалить файл sing-box {}: {err}", path.display()));
                    }
                }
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
                    r.ports.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                    stop_child(r.child);
                }
                ports.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            }
        }
        for (id, e) in wanted {
            if let Some(r) = runs.get_mut(id) {
                if !Arc::ptr_eq(&r.ports, ports) {
                    r.ports.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
                    r.ports = ports.clone();
                }
                if let Some(port) = r.port {
                    ports.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), port);
                }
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
            runs.insert(id.to_string(), Run { child: None, port: None, ports: ports.clone(), link: e.proxy.pass.clone(), gen });
            let inner = self.inner.clone();

            let id = id.to_string();
            let name = e.name.clone();
            let mut workers = self.inner.workers.lock().unwrap_or_else(|e| e.into_inner());
            workers.retain(|w| !w.is_finished());
            workers.push(std::thread::spawn(move || start(inner, id, name, v, gen)));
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
        let (drained, workers) = {
            let mut runs = self.inner.runs.lock().unwrap_or_else(|e| e.into_inner());
            let workers = std::mem::take(&mut *self.inner.workers.lock().unwrap_or_else(|e| e.into_inner()));
            (runs.drain().collect::<Vec<_>>(), workers)
        };
        for worker in workers {
            if worker.thread().id() != std::thread::current().id() && worker.join().is_err() {
                log(&self.inner, "Поток запуска sing-box аварийно завершился".into());
            }
        }
        for (id, r) in drained {
            r.ports.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            stop_child(r.child);
        }
        self.cleanup_stale();
    }
}

impl Drop for SingBox {
    fn drop(&mut self) {
        self.stop_all();
    }
}

fn stop_child(c: Option<Child>) {
    if let Some(mut c) = c {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn log(inner: &Inner, s: String) {
    if let Some(f) = inner.log.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        f(s);
    }
}

#[cfg(windows)]
fn owns_listener(pid: u32, port: u16) -> bool {
    #[link(name = "iphlpapi")]
    extern "system" {
        fn GetExtendedTcpTable(table: *mut std::ffi::c_void, size: *mut u32,
            order: i32, family: u32, class: i32, reserved: u32) -> u32;
    }
    let mut size = 0;
    // SAFETY: первый вызов запрашивает размер, второй получает буфер этого размера.
    unsafe {
        if GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, 2, 3, 0) != 122 || size < 4 {
            return false;
        }
        let mut buf = vec![0u32; (size as usize).div_ceil(4)];
        if GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut size, 0, 2, 3, 0) != 0 {
            return false;
        }
        // MIB_TCPTABLE_OWNER_PID: число записей, затем по шесть DWORD.
        buf[1..].as_chunks::<6>().0.iter().take(buf[0] as usize).any(|r|
            r[5] == pid && r[1].to_ne_bytes() == [127,0,0,1] && u16::from_be(r[2] as u16) == port)
    }
}

#[cfg(target_os = "linux")]
fn owns_listener(pid: u32, port: u16) -> bool {
    let Ok(table) = std::fs::read_to_string(format!("/proc/{pid}/net/tcp")) else { return false };
    let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { return false };
    let addr = format!("0100007F:{port:04X}");
    let sockets: Vec<_> = fds.flatten().filter_map(|f| std::fs::read_link(f.path()).ok()).collect();
    table.lines().any(|line| {
        let fields: Vec<_> = line.split_whitespace().collect();
        fields.len() > 9 && fields[1] == addr && fields[3] == "0A" &&
            sockets.contains(&PathBuf::from(format!("socket:[{}]", fields[9])))
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn owns_listener(_: u32, _: u16) -> bool { false }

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

fn start(inner: Arc<Inner>, id: String, name: String, v: crate::vless::Vless, gen: u64) {
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match try_start(&inner, &id, gen, &v) {
            Outcome::Ready(child, port) => {
                let mut runs = inner.runs.lock().unwrap_or_else(|e| e.into_inner());
                match runs.get_mut(&id) {
                    Some(r) if r.gen == gen => {
                        r.child = Some(child);
                        r.port = Some(port);
                        r.ports.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), port);
                        drop(runs);
                        log(&inner, format!("sing-box для «{name}» запущен на 127.0.0.1:{port}"));
                    }
                    _ => {
                        // прокси удалили или изменили, пока шёл запуск
                        drop(runs);
                        stop_child(Some(child));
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
    log(&inner, format!("sing-box для «{name}» не запустился: {last}"));
    let mut runs = inner.runs.lock().unwrap_or_else(|e| e.into_inner());
    if runs.get(&id).is_some_and(|r| r.gen == gen) {
        runs.remove(&id);
    }

}

fn try_start(inner: &Inner, id: &str, gen: u64, v: &crate::vless::Vless) -> Outcome {
    let Some(bin) = &inner.bin else { return Outcome::Failed("sing-box не найден рядом с программой".into()) };
    let port = match (inner.pick_port.lock().unwrap_or_else(|e| e.into_inner()))() {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(e),
    };
    let current = || inner.runs.lock().unwrap_or_else(|e| e.into_inner()).get(id).is_some_and(|r| r.gen == gen);
    if !current() { return Outcome::Failed("запуск отменён".into()) }
    if std::net::TcpListener::bind(("127.0.0.1", port)).is_err() {
        return Outcome::Exited("порт занят".into(), true);
    }
    let body = match serde_json::to_vec(&v.singbox_config(port)) {
        Ok(b) => b,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    let mut cmd = Command::new(bin);
    cmd.args(["run", "-c", "stdin"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {

            return Outcome::Failed(format!("процесс не запустился: {e}"));
        }
    };
    if !child.stdin.take().is_some_and(|mut input| input.write_all(&body).is_ok()) {
        stop_child(Some(child));
        return Outcome::Failed("не удалось передать настройки sing-box".into());
    }
    let t = Instant::now();
    loop {
        if !current() {
            stop_child(Some(child));
            return Outcome::Failed("запуск отменён".into());
        }
        if let Ok(Some(st)) = child.try_wait() {
            let busy = std::net::TcpListener::bind(("127.0.0.1", port)).is_err();
            break Outcome::Exited(format!("процесс завершился ({st})"), busy);
        }
        if owns_listener(child.id(), port) && socks_ready(port) && matches!(child.try_wait(), Ok(None)) {
            break Outcome::Ready(child, port);
        }
        if t.elapsed() > READY_TIMEOUT {
            stop_child(Some(child));
            break Outcome::Failed(format!("SOCKS на порту {port} не ответил за {} с", READY_TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn listener_belongs_to_its_process() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(owns_listener(std::process::id(), port));
        assert!(!owns_listener(0, port));
    }

    #[test]
    fn own_file_names() {
        for name in ["abc.json", "123.log", "deadbeef.json", "2026-01-01.log"] { assert!(!is_own_file(name)); }
        assert!(is_own_file("a1b2c3d4e5f6.json") && is_own_file("a1b2c3d4e5f6.log"));
        assert!(!is_own_file("settings.json") && !is_own_file("notes.txt") && !is_own_file("a1b2.json.bak"));
    }

    #[test]
    fn cleanup_keeps_foreign_files() {
        let d = tempfile::tempdir().unwrap();
        let old = crate::vless::parse_vless("vless://00000000-0000-0000-0000-000000000001@127.0.0.1:443").unwrap();
        std::fs::write(d.path().join("abcdef012345.json"), old.singbox_config(12345).to_string()).unwrap();
        std::fs::write(d.path().join("123456789abc.json"), b"{}").unwrap();
        std::fs::write(d.path().join("000000000001.log"), b"keep").unwrap();
        std::fs::write(d.path().join("abcdef012345.log"), b"").unwrap();
        std::fs::write(d.path().join("readme.txt"), b"keep").unwrap();
        std::fs::write(d.path().join("other-app.json"), b"keep").unwrap();
        let sb = SingBox::with_dir(None, d.path().to_path_buf());
        sb.cleanup_stale();
        let mut left: Vec<String> = std::fs::read_dir(d.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, vec!["000000000001.log", "123456789abc.json", "other-app.json", "readme.txt"]);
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
