//! Запуск sing-box для прокси по ссылкам vless:// и hysteria2://: локальный SOCKS на 127.0.0.1.
//!
//! Конфигурация передаётся через stdin, без временных файлов.
//! Порт попадает в рабочую карту только после проверки, что на нём отвечает именно наш SOCKS.
//! Запуск идёт в отдельном потоке и не держит окно.

use crate::config::{app_dir, ProxyEntry};
use crate::link::backoff;
use crate::lock;
use crate::proxy::parse_link;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Порты готовых прокси sing-box (id -> порт) и отметки о тех, что не запустились.
/// Если прокси нет ни там, ни там, его sing-box ещё запускается.
#[derive(Default)]
pub struct SingboxPorts {
    ready: Mutex<HashMap<String, u16>>,
    failed: Mutex<HashSet<String>>,
}

pub type Ports = Arc<SingboxPorts>;

impl std::ops::Deref for SingboxPorts {
    type Target = Mutex<HashMap<String, u16>>;
    fn deref(&self) -> &Self::Target {
        &self.ready
    }
}

impl SingboxPorts {
    pub fn mark_failed(&self, id: &str) {
        lock(&self.failed).insert(id.to_string());
    }

    pub(crate) fn starting(&self, id: &str) -> bool {
        !lock(&self.ready).contains_key(id) && !lock(&self.failed).contains(id)
    }

    /// Только что добавленный прокси sing-box ещё поднимает, и это не отказ прокси: ждёт исхода, но не дольше `limit`.
    pub async fn wait_start(&self, id: &str, limit: Duration) {
        let asked = Instant::now();
        while self.starting(id) && asked.elapsed() < limit {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

pub type LogFn = Arc<dyn Fn(String) + Send + Sync>;

/// Сколько раз пробовать новый порт, если запуск не удался.
const ATTEMPTS: usize = 3;
/// Сколько ждать готовности SOCKS после запуска.
const READY_TIMEOUT: Duration = Duration::from_secs(8);
/// Проработавший дольше считается здоровым: пауза перед следующим запуском снова самая короткая.
const STEADY: Duration = Duration::from_secs(60);

struct Run {
    /// None — процесс ещё запускается.
    child: Option<Child>,
    ports: Ports,
    port: Option<u16>,
    /// Ссылка, с которой запущен процесс (чтобы заметить изменение).
    link: String,
    /// Номер запуска: устаревший поток запуска не запишет свой результат.
    gen: u64,
    /// Сколько раз подряд процесс падал вскоре после запуска: от этого зависит пауза перед новым.
    crashes: u32,
}

struct Inner {
    bin: Option<PathBuf>,
    dir: PathBuf,
    runs: Mutex<HashMap<String, Run>>,
    gen: AtomicU64,
    workers: Mutex<Vec<std::thread::JoinHandle<()>>>,
    log: Mutex<Option<LogFn>>,
    on_exit: Mutex<Option<LogFn>>,
    pick_port: Mutex<Box<dyn FnMut() -> Result<u16, String> + Send>>,
}

pub struct SingBox {
    inner: Arc<Inner>,
}

fn free_port() -> Result<u16, String> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| format!("не удалось найти свободный порт: {e}"))
}

/// Свои файлы в каталоге sing-box: «<12 шестнадцатеричных символов>.json».
fn is_own_file(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    ext == "json" && stem.len() == 12 && stem.bytes().all(|b| b.is_ascii_hexdigit())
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
            inner: Arc::new(Inner {
                bin,
                dir,
                runs: Default::default(),
                gen: Default::default(),
                workers: Default::default(),
                log: Default::default(),
                on_exit: Default::default(),
                pick_port: Mutex::new(Box::new(free_port)),
            }),
        }
    }

    /// Куда писать сообщения о запуске (журнал программы).
    pub fn set_log(&self, f: LogFn) {
        *lock(&self.inner.log) = Some(f);
    }

    /// Вызывается с id прокси, когда его sing-box завершился сам. Новый запустится и без этого.
    pub fn set_on_exit(&self, f: LogFn) {
        *lock(&self.inner.on_exit) = Some(f);
    }

    /// Для тестов: как выбирать порт.
    pub fn set_port_picker(&self, f: impl FnMut() -> Result<u16, String> + Send + 'static) {
        *lock(&self.inner.pick_port) = Box::new(f);
    }

    /// Удаляет свои файлы, оставшиеся после аварийного завершения. Чужие файлы не трогает.
    pub fn cleanup_stale(&self) {
        let runs = lock(&self.inner.runs);
        let Ok(rd) = std::fs::read_dir(&self.inner.dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let stem = name.rsplit_once('.').map(|x| x.0).unwrap_or("");
            if !is_own_file(&name) || runs.contains_key(stem)
                || !e.file_type().is_ok_and(|ty| ty.is_file()) {
                continue;
            }
            // Одного совпадения имени недостаточно. Проверяем формат старого
            // профиля AIRoute. Отдельные логи неизвестного происхождения оставляем.
            let Some(v) = std::fs::read(e.path()).ok()
                .and_then(|data| serde_json::from_slice::<Value>(&data).ok()) else { continue };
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

    /// Запускает sing-box для всех прокси, которые работают через него, и останавливает лишние.
    /// Возвращает ошибки, известные сразу; ошибки запуска пишутся в журнал.
    pub fn sync(&self, entries: &[ProxyEntry], ports: &Ports) -> Vec<String> {
        let wanted: HashMap<&str, &ProxyEntry> = entries.iter().filter(|e| e.proxy.via_singbox()).map(|e| (e.id.as_str(), e)).collect();
        let mut runs = lock(&self.inner.runs);
        stop_obsolete(&mut runs, &wanted, ports);
        // порядок ошибок — как в списке прокси
        let mut errs = vec![];
        for e in entries.iter().filter(|e| wanted.get(e.id.as_str()).is_some_and(|w| std::ptr::eq(*w, *e))) {
            match runs.get_mut(&e.id) {
                Some(run) => hand_over(run, &e.id, ports),
                None => {
                    if let Err(err) = self.launch(&mut runs, e, ports) {
                        ports.mark_failed(&e.id);
                        errs.push(err);
                    }
                }
            }
        }
        errs
    }

    /// Заводит запись о запуске и поток, который доведёт его до готовности.
    fn launch(&self, runs: &mut HashMap<String, Run>, e: &ProxyEntry, ports: &Ports) -> Result<(), String> {
        if !safe_id(&e.id) {
            return Err(format!("{}: неподходящий идентификатор прокси", e.name));
        }
        let link = parse_link(&e.proxy.pass)
            .ok_or_else(|| format!("{}: нет ссылки подключения — добавьте прокси заново", e.name))?
            .map_err(|err| format!("{}: {err}", e.name))?;
        if self.inner.bin.is_none() {
            return Err("sing-box не найден рядом с программой".into());
        }
        lock(&ports.failed).remove(&e.id);
        let gen = self.inner.gen.fetch_add(1, Ordering::Relaxed) + 1;
        runs.insert(e.id.clone(), Run { child: None, port: None, ports: ports.clone(), link: e.proxy.pass.clone(), gen, crashes: 0 });
        let (inner, id, name) = (self.inner.clone(), e.id.clone(), e.name.clone());
        let mut workers = lock(&self.inner.workers);
        workers.retain(|w| !w.is_finished());
        workers.push(std::thread::spawn(move || start(inner, id, name, link.outbound, gen)));
        Ok(())
    }

    /// Ждёт, пока прокси с этим id будет готов (для тестов и проверки).
    pub fn wait_ready(&self, id: &str, ports: &Ports, timeout: Duration) -> Option<u16> {
        let t = Instant::now();
        while t.elapsed() < timeout {
            if let Some(p) = lock(ports).get(id) {
                return Some(*p);
            }
            if !lock(&self.inner.runs).contains_key(id) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Сколько процессов sing-box сейчас запущено или запускается.
    pub fn running(&self) -> usize {
        lock(&self.inner.runs).len()
    }

    pub fn stop_all(&self) {
        let (drained, workers) = {
            let mut runs = lock(&self.inner.runs);
            let workers = std::mem::take(&mut *lock(&self.inner.workers));
            (runs.drain().collect::<Vec<_>>(), workers)
        };
        for worker in workers {
            if worker.thread().id() != std::thread::current().id() && worker.join().is_err() {
                log(&self.inner, "Поток запуска sing-box аварийно завершился".into());
            }
        }
        for (id, r) in drained {
            lock(&r.ports).remove(&id);
            stop_child(r.child);
        }
        self.cleanup_stale();
    }
}

/// Останавливает процессы удалённых и изменённых прокси и убирает записи о тех, что завершились сами.
fn stop_obsolete(runs: &mut HashMap<String, Run>, wanted: &HashMap<&str, &ProxyEntry>, ports: &Ports) {
    let obsolete: Vec<String> = runs
        .iter_mut()
        .filter_map(|(id, r)| {
            let keep = wanted.get(id.as_str()).is_some_and(|e| r.link == e.proxy.pass);
            let dead = r.child.as_mut().is_some_and(|c| c.try_wait().ok().flatten().is_some());
            (!keep || dead).then(|| id.clone())
        })
        .collect();
    for id in obsolete {
        if let Some(r) = runs.remove(&id) {
            lock(&r.ports).remove(&id);
            stop_child(r.child);
        }
        lock(ports).remove(&id);
    }
}

/// Процесс уже есть: переносит его порт в карту нового релея.
fn hand_over(run: &mut Run, id: &str, ports: &Ports) {
    if !Arc::ptr_eq(&run.ports, ports) {
        lock(&run.ports).remove(id);
        run.ports = ports.clone();
    }
    if let Some(port) = run.port {
        lock(ports).insert(id.to_string(), port);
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
    if let Some(f) = lock(&inner.log).as_ref() {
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

/// `lsof` называет только сокеты процесса `pid`, слушающие этот порт на 127.0.0.1.
#[cfg(target_os = "macos")]
fn owns_listener(pid: u32, port: u16) -> bool {
    Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-p", &pid.to_string(), &format!("-iTCP@127.0.0.1:{port}"), "-sTCP:LISTEN", "-Fp"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).lines().any(|l| l.strip_prefix('p') == Some(&pid.to_string())))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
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
    /// Процесс завершился сам; при занятом порте стоит взять другой.
    Exited { reason: String, port_busy: bool },
    Failed(String),
}

/// Описатель процесса для ожидания: сам Child остаётся в списке запусков, иначе его нельзя было бы остановить.
#[cfg(windows)]
type Handle = Option<std::os::windows::io::OwnedHandle>;
#[cfg(not(windows))]
type Handle = ();

#[cfg(windows)]
fn handle_of(child: &Child) -> Handle {
    use std::os::windows::io::AsHandle;
    child.as_handle().try_clone_to_owned().ok()
}
#[cfg(not(windows))]
fn handle_of(_: &Child) -> Handle {}

/// Ждёт конца процесса.
fn wait_exit(inner: &Inner, id: &str, gen: u64, handle: Handle) {
    #[cfg(windows)]
    if let Some(handle) = handle {
        use std::os::windows::io::{AsRawHandle, RawHandle};
        #[link(name = "kernel32")]
        extern "system" {
            fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
        }
        // SAFETY: описатель принадлежит этому потоку и жив до конца ожидания
        unsafe { WaitForSingleObject(handle.as_raw_handle(), u32::MAX) };
        return;
    }
    #[cfg(not(windows))]
    let () = handle;
    let running = || {
        let mut runs = lock(&inner.runs);
        let child = runs.get_mut(id).filter(|r| r.gen == gen).and_then(|r| r.child.as_mut());
        child.is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    };
    while running() {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Следит за запущенным sing-box: если он завершился сам, убирает его порт и запускает заново с нарастающей паузой.
fn supervise(inner: Arc<Inner>, id: String, name: String, outbound: Value, gen: u64, handle: Handle) {
    let started = Instant::now();
    wait_exit(&inner, &id, gen, handle);
    let pause = {
        let mut runs = lock(&inner.runs);
        // остановленный нарочно уже вычеркнут из списка
        let Some(run) = runs.get_mut(&id).filter(|r| r.gen == gen) else { return };
        let Some(mut child) = run.child.take() else { return };
        let _ = child.wait();
        run.port = None;
        lock(&run.ports).remove(&id);
        run.crashes = if started.elapsed() > STEADY { 1 } else { run.crashes + 1 };
        backoff(run.crashes)
    };
    log(&inner, format!("sing-box для «{name}» завершился, запускаю снова через {} с", pause.as_secs()));
    let notify = lock(&inner.on_exit).clone();
    if let Some(notify) = notify {
        notify(id.clone());
    }
    std::thread::sleep(pause);
    let runs = lock(&inner.runs);
    if runs.get(&id).is_some_and(|r| r.gen == gen && r.child.is_none()) {
        let again = inner.clone();
        lock(&inner.workers).push(std::thread::spawn(move || start(again, id, name, outbound, gen)));
    }
}

fn start(inner: Arc<Inner>, id: String, name: String, outbound: Value, gen: u64) {
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        match try_start(&inner, &id, gen, &outbound) {
            Outcome::Ready(child, port) => return publish(inner, id, name, outbound, gen, child, port),
            Outcome::Exited { reason, port_busy } => {
                last = reason;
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
    let mut runs = lock(&inner.runs);
    if runs.get(&id).is_some_and(|r| r.gen == gen) {
        if let Some(r) = runs.remove(&id) {
            r.ports.mark_failed(&id);
        }
    }
}

/// Записывает готовый процесс и его порт. Если прокси за это время удалили или изменили, процесс останавливается.
fn publish(inner: Arc<Inner>, id: String, name: String, outbound: Value, gen: u64, child: Child, port: u16) {
    let handle = handle_of(&child);
    let mut runs = lock(&inner.runs);
    let Some(r) = runs.get_mut(&id).filter(|r| r.gen == gen) else {
        drop(runs);
        return stop_child(Some(child));
    };
    r.child = Some(child);
    r.port = Some(port);
    lock(&r.ports).insert(id.clone(), port);
    drop(runs);
    log(&inner, format!("sing-box для «{name}» запущен на 127.0.0.1:{port}"));
    std::thread::spawn(move || supervise(inner, id, name, outbound, gen, handle));
}

fn try_start(inner: &Inner, id: &str, gen: u64, outbound: &Value) -> Outcome {
    let Some(bin) = &inner.bin else { return Outcome::Failed("sing-box не найден рядом с программой".into()) };
    let port = match (lock(&inner.pick_port))() {
        Ok(p) => p,
        Err(e) => return Outcome::Failed(e),
    };
    let current = || lock(&inner.runs).get(id).is_some_and(|r| r.gen == gen);
    if !current() {
        return Outcome::Failed("запуск отменён".into());
    }
    if std::net::TcpListener::bind(("127.0.0.1", port)).is_err() {
        return Outcome::Exited { reason: "порт занят".into(), port_busy: true };
    }
    let (child, refusal) = match spawn_singbox(bin, &config(outbound, port), |e| log(inner, e)) {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(e),
    };
    wait_socks(child, refusal, port, current)
}

/// Полная конфигурация sing-box: локальный вход SOCKS/HTTP на 127.0.0.1:port.
pub fn config(outbound: &Value, local_port: u16) -> Value {
    json!({
        "log": {"level": "warn", "timestamp": true},
        "inbounds": [{"type": "mixed", "tag": "in", "listen": "127.0.0.1", "listen_port": local_port}],
        // только прокси: прямому выходу неоткуда взяться даже при ошибке в маршрутах
        "outbounds": [outbound],
        "route": {"final": "proxy"}
    })
}

/// Запускает sing-box и передаёт ему настройки через stdin. Из второго значения после конца процесса
/// читается, чем sing-box объяснил отказ.
fn spawn_singbox(bin: &Path, config: &Value, warn: impl FnOnce(String)) -> Result<(Child, Receiver<String>), String> {
    let body = serde_json::to_vec(config).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(bin);
    cmd.args(["run", "-c", "stdin", "--disable-color"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("процесс не запустился: {e}"))?;
    // До настроек sing-box только ждёт stdin: ни порта, ни пароля у него ещё нет. Поэтому привязка здесь не
    // опаздывает: погибни AIRoute раньше неё, он прочтёт конец ввода и выйдет сам.
    #[cfg(any(windows, target_os = "macos"))]
    if let Err(e) = crate::platform::end_with_us(&child) {
        // прокси без привязки лучше, чем никакого
        warn(format!("sing-box может остаться после аварийного завершения AIRoute: {e}"));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = warn;
    let (said, refusal) = std::sync::mpsc::channel();
    if let Some(stderr) = child.stderr.take() {
        std::thread::spawn(move || said.send(read_refusal(stderr)));
    }
    // не принял настройки — значит уже выходит: это и его причину увидит wait_socks
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(&body);
    }
    Ok((child, refusal))
}

/// Читает stderr до конца (иначе на полной трубе sing-box встал бы) и запоминает, чем он объяснил отказ:
/// строку FATAL или panic, а без них первую.
fn read_refusal(stderr: impl Read) -> String {
    let mut input = std::io::BufReader::new(stderr);
    let (mut line, mut first, mut fatal) = (vec![], String::new(), String::new());
    while (&mut input).take(512).read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line).trim().to_string();
        line.clear();
        if fatal.is_empty() {
            if let Some((_, why)) = text.split_once("FATAL") {
                fatal = why.trim_start_matches(|c: char| c == '[' || c == ']' || c.is_ascii_digit()).trim().to_string();
            } else if text.starts_with("panic:") {
                fatal = text.clone();
            }
        }
        if first.is_empty() {
            first = text;
        }
    }
    if fatal.is_empty() { first } else { fatal }
}

/// Ждёт, пока на порту ответит SOCKS именно этого процесса.
fn wait_socks(mut child: Child, refusal: Receiver<String>, port: u16, current: impl Fn() -> bool) -> Outcome {
    let t = Instant::now();
    loop {
        if !current() {
            stop_child(Some(child));
            return Outcome::Failed("запуск отменён".into());
        }
        if let Ok(Some(st)) = child.try_wait() {
            let port_busy = std::net::TcpListener::bind(("127.0.0.1", port)).is_err();
            let reason = match refusal.recv_timeout(Duration::from_secs(1)) {
                Ok(said) if !said.is_empty() => format!("sing-box отказал: {said}"),
                _ => format!("процесс завершился ({st})"),
            };
            return Outcome::Exited { reason, port_busy };
        }
        if owns_listener(child.id(), port) && socks_ready(port) && matches!(child.try_wait(), Ok(None)) {
            return Outcome::Ready(child, port);
        }
        if t.elapsed() > READY_TIMEOUT {
            stop_child(Some(child));
            return Outcome::Failed(format!("SOCKS на порту {port} не ответил за {} с", READY_TIMEOUT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_just_added_proxy_is_waited_for() {
        let ports = Ports::default();
        let later = ports.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            lock(&later).insert("new".into(), 1080);
        });
        ports.wait_start("new", Duration::from_secs(5)).await;
        assert_eq!(lock(&ports).get("new"), Some(&1080));
        // не запустившийся ждать нечего
        ports.mark_failed("broken");
        let asked = Instant::now();
        ports.wait_start("broken", Duration::from_secs(5)).await;
        assert!(asked.elapsed() < Duration::from_secs(1));
    }
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn listener_belongs_to_its_process() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(owns_listener(std::process::id(), port));
        assert!(!owns_listener(0, port));
    }

    #[test]
    fn the_only_way_out_is_the_proxy() {
        let config = config(&json!({"type": "vless", "tag": "proxy"}), 1);
        assert_eq!(config["outbounds"], json!([{"type": "vless", "tag": "proxy"}]));
        assert_eq!(config["route"]["final"], "proxy");
    }

    #[test]
    fn the_refusal_is_the_fatal_line() {
        let said = |text: &str| read_refusal(text.as_bytes());
        assert_eq!(said("WARN[0000] old option\r\nFATAL[0000] initialize outbound[0]: unsupported flow: x\r\n"), "initialize outbound[0]: unsupported flow: x");
        assert_eq!(said("panic: index out of range\n\ngoroutine 1 [running]:\n"), "panic: index out of range");
        assert_eq!(said("\nне тот файл\nещё строка"), "не тот файл");
        assert_eq!(said(""), "");
        assert!(said(&"x".repeat(100_000)).len() <= 512);
    }

    /// Помощник проверки ниже: отдельная копия тестов запускает «sing-box» и обычную программу и ждёт, пока её убьют.
    #[test]
    #[cfg(windows)]
    #[ignore = "запускается только проверкой singbox_ends_with_the_program"]
    #[allow(clippy::zombie_processes)] // обычную программу и надо оставить без присмотра
    fn job_helper() {
        let Some(dir) = std::env::var_os("AIROUTE_JOB_TEST") else { return };
        let (bound, _) = spawn_singbox(&Path::new(&dir).join("fake.cmd"), &json!({}), |e| panic!("{e}")).unwrap();
        let free = Command::new(r"C:\Windows\System32\PING.EXE").args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        println!("pids {} {}", bound.id(), free.id());
        std::thread::sleep(Duration::from_secs(30));
    }

    /// Было: после сбоя или принудительного завершения AIRoute её sing-box оставался с открытым портом и паролем.
    #[test]
    #[cfg(windows)]
    fn singbox_ends_with_the_program() {
        use std::io::BufRead;
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
        let d = tempfile::tempdir().unwrap();
        // как sing-box: сначала читает настройки из stdin, потом работает
        std::fs::write(d.path().join("fake.cmd"), "@set /p x=\r\n@ping -n 30 127.0.0.1 >nul\r\n").unwrap();
        let mut helper = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "singbox::tests::job_helper", "--include-ignored", "--nocapture"])
            .env("AIROUTE_JOB_TEST", d.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = std::io::BufReader::new(helper.stdout.take().unwrap()).lines().map_while(Result::ok);
        let pids: Vec<u32> = lines
            .find_map(|l| l.split_once("pids ").map(|(_, p)| p.split_whitespace().map(|n| n.parse().unwrap()).collect()))
            .expect("помощник не запустил процессы");
        // описатели открыты, пока помощник жив: номера не успеют достаться другим
        // SAFETY: описатели закрываются ниже
        let open = |pid| unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) }.unwrap();
        let (bound, free) = (open(pids[0]), open(pids[1]));
        helper.kill().unwrap();
        helper.wait().unwrap();
        // SAFETY: описатели открыты выше и закрываются здесь же
        unsafe {
            let ended = WaitForSingleObject(bound, 5000) == WAIT_OBJECT_0;
            let survived = WaitForSingleObject(free, 500) == WAIT_TIMEOUT;
            for process in [bound, free] {
                let _ = TerminateProcess(process, 0);
                let _ = CloseHandle(process);
            }
            assert!(ended, "sing-box пережил программу");
            assert!(survived, "обычная программа закрыта вместе с AIRoute");
        }
    }

    #[test]
    fn own_file_names() {
        for name in ["abc.json", "123.log", "deadbeef.json", "2026-01-01.log"] { assert!(!is_own_file(name)); }
        assert!(is_own_file("a1b2c3d4e5f6.json") && !is_own_file("a1b2c3d4e5f6.log"));
        assert!(!is_own_file("settings.json") && !is_own_file("notes.txt") && !is_own_file("a1b2.json.bak"));
    }

    #[test]
    fn cleanup_keeps_foreign_files() {
        let d = tempfile::tempdir().unwrap();
        let old = crate::vless::parse_vless("vless://00000000-0000-0000-0000-000000000001@127.0.0.1:443").unwrap();
        std::fs::write(d.path().join("abcdef012345.json"), config(&old.outbound(), 12345).to_string()).unwrap();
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
