//! Процессы macOS: список, заморозка SIGSTOP/SIGCONT, запись замороженного и его возврат.
//! Собирается и при `fake-system`: проверки замораживают настоящие подставные программы. Все сигналы идут через
//! `signal`, а в отладочной сборке и проверках он пропускает только программы из `$TMPDIR/**/airoute-test*`.
//!
//! Сама система ничего не размораживает, поэтому замороженное записывается в `frozen-<pid владельца>.json` до
//! SIGSTOP. Файл разбирают: «мертвая рука» сторожа, следующий сторож и программа (`recover`).

use super::rules::Seen;
use super::safety::{self, Proc, Shield, Why};
#[cfg(not(test))]
use crate::config::app_dir;
use crate::platform::filetime;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const PROC_PIDT_SHORTBSDINFO: libc::c_int = 13;
const PROC_FLAG_TRACED: u32 = 2;
/// Сколько ждать, пока система покажет остановку.
const STOP_WAIT: Duration = Duration::from_millis(200);

/// `struct proc_bsdshortinfo` из sys/proc_info.h: отдаётся и по чужим процессам (например, root `login`).
#[repr(C)]
struct ShortInfo {
    pid: u32,
    ppid: u32,
    pgid: u32,
    status: u32,
    comm: [u8; 16],
    flags: u32,
    uid: u32,
    gid: u32,
    ruid: u32,
    rgid: u32,
    svuid: u32,
    svgid: u32,
    rfu: u32,
}

fn pid_info<T>(pid: i32, flavor: libc::c_int) -> Option<T> {
    // SAFETY: структуры ядра из одних чисел, нули для них годятся; размер передан вместе с буфером
    unsafe {
        let mut out: T = zeroed();
        let size = size_of::<T>() as libc::c_int;
        (libc::proc_pidinfo(pid, flavor, 0, (&mut out as *mut T).cast(), size) == size).then_some(out)
    }
}

/// Полный путь exe; пусто, если система его не отдала.
pub fn image_path(pid: u32) -> String {
    let mut buf = [0u8; 4096];
    let Ok(pid) = i32::try_from(pid) else { return String::new() };
    // SAFETY: размер буфера передан вместе с ним
    let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    String::from_utf8_lossy(&buf[..usize::try_from(len).unwrap_or(0)]).into_owned()
}

/// Один процесс; None — его нет (или уже только запись о завершившемся).
pub fn info(pid: u32) -> Option<Proc> {
    let id = i32::try_from(pid).ok().filter(|&p| p > 0)?;
    if let Some(i) = pid_info::<libc::proc_bsdinfo>(id, libc::PROC_PIDTBSDINFO) {
        if i.pbi_status == libc::SZOMB {
            return None;
        }
        return Some(Proc {
            pid,
            parent: i.pbi_ppid,
            uid: i.pbi_uid,
            ruid: i.pbi_ruid,
            created: filetime(i.pbi_start_tvsec as i64, i.pbi_start_tvusec as i64),
            image: image_path(pid),
            tty: i.e_tdev != u32::MAX && i.e_tdev != 0,
            traced: i.pbi_flags & PROC_FLAG_TRACED != 0,
            stopped: i.pbi_status == libc::SSTOP,
        });
    }
    // чужой процесс: только чтобы не обрывалась цепочка родителей; времени запуска нет, заморозить его нельзя
    let s = pid_info::<ShortInfo>(id, PROC_PIDT_SHORTBSDINFO)?;
    (s.status != libc::SZOMB).then(|| Proc { pid, parent: s.ppid, uid: s.uid, ruid: s.ruid, image: image_path(pid), ..Proc::default() })
}

/// Все процессы, какие видно. Пусто — система не ответила.
pub fn table() -> Vec<Proc> {
    let mut pids = vec![0i32; 4096];
    loop {
        // SAFETY: размер в байтах передан вместе с буфером
        let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as libc::c_int) };
        let Ok(n) = usize::try_from(n) else { return vec![] };
        if n < pids.len() {
            pids.truncate(n);
            break;
        }
        pids.resize(pids.len() * 2, 0);
    }
    pids.into_iter().filter_map(|p| info(u32::try_from(p).ok()?)).collect()
}

/// Аргументы процесса. Окружение, идущее в той же области памяти следом, не читается.
pub fn argv(pid: u32) -> Option<Vec<String>> {
    let pid = i32::try_from(pid).ok()?;
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size = 0;
    // SAFETY: первый вызов спрашивает размер, второй получает буфер этого размера
    unsafe {
        if libc::sysctl(mib.as_mut_ptr(), 3, std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) != 0 {
            return None;
        }
        let mut buf = vec![0u8; size];
        if libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) != 0 {
            return None;
        }
        buf.truncate(size);
        parse_args(&buf)
    }
}

/// `int argc`, путь exe, нули, затем `argc` строк.
fn parse_args(buf: &[u8]) -> Option<Vec<String>> {
    let argc = usize::try_from(i32::from_ne_bytes(buf.get(..4)?.try_into().ok()?)).ok()?;
    let rest = &buf[4..];
    let path_end = rest.iter().position(|&b| b == 0)?;
    let start = path_end + rest[path_end..].iter().position(|&b| b != 0)?;
    Some(rest[start..].split(|&b| b == 0).take(argc).map(|a| String::from_utf8_lossy(a).into_owned()).collect())
}

/// Аргументы одной строкой, которую `rules::arguments` разбирает обратно в те же аргументы.
fn command_line(args: &[String]) -> String {
    let quote = |arg: &String| {
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.extend(std::iter::repeat_n('\\', slashes + 1));
                    slashes = 0;
                }
                _ => slashes = 0,
            }
            out.push(c);
        }
        out.extend(std::iter::repeat_n('\\', slashes));
        out.push('"');
        out
    };
    args.iter().map(quote).collect::<Vec<_>>().join(" ")
}

/// Командная строка node: скрипт по настоящему пути (запускают его обычно по ссылке из bin).
fn node_command(pid: u32, image: &str) -> Option<String> {
    if Path::new(image).file_name()? != "node" {
        return None;
    }
    let mut args = argv(pid)?;
    for arg in args.iter_mut().skip(1).filter(|a| a.starts_with('/')) {
        if let Ok(real) = std::fs::canonicalize(arg.as_str()) {
            *arg = real.to_string_lossy().into_owned();
        }
    }
    Some(command_line(&args))
}

/// Пользователь AIRoute.
pub fn uid() -> u32 {
    // SAFETY: без аргументов и ошибок
    unsafe { libc::getuid() }
}

/// Кого нельзя трогать этому процессу: считается один раз, пока все предки ещё живы.
pub fn shield() -> &'static Shield {
    static SHIELD: OnceLock<Shield> = OnceLock::new();
    SHIELD.get_or_init(|| Shield::new(&[std::process::id()], info))
}

/// Предохранитель отладочной сборки и проверок.
#[cfg(any(test, debug_assertions, feature = "fake-system"))]
pub(crate) fn allowed(image: &str) -> bool {
    let temp = std::env::temp_dir();
    let temp = std::fs::canonicalize(&temp).unwrap_or(temp);
    Path::new(image)
        .strip_prefix(&temp)
        .is_ok_and(|rest| rest.components().any(|c| c.as_os_str().to_string_lossy().starts_with("airoute-test")))
}

#[cfg(not(any(test, debug_assertions, feature = "fake-system")))]
pub(crate) fn allowed(_image: &str) -> bool {
    true
}

/// Единственное место, откуда идут сигналы: тот же ли это процесс и можно ли его вообще трогать.
/// Номера 0 и 1 и отрицательные (группы процессов) недостижимы.
pub(crate) fn signal(pid: u32, created: i64, sig: libc::c_int) -> io::Result<()> {
    let gone = || io::Error::from(io::ErrorKind::NotFound);
    let p = info(pid).filter(|p| p.created == created && created != 0).ok_or_else(gone)?;
    let id = i32::try_from(pid).ok().filter(|&id| id > 1).ok_or_else(gone)?;
    // продолжить (SIGCONT) можно и защищённого, всё остальное — нет
    if pid == std::process::id() || sig != libc::SIGCONT && sig != 0 && shield().covers(&p) || !allowed(&p.image) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: номер положительный и проверен выше
    match unsafe { libc::kill(id, sig) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn creation_time(pid: u32) -> Option<i64> {
    info(pid).map(|p| p.created).filter(|&c| c != 0)
}

// ---------- запись замороженного ----------

#[derive(Serialize, Deserialize)]
struct Book {
    owner: u32,
    created: i64,
    held: Vec<(u32, i64)>,
}

#[cfg(not(test))]
fn book_dir() -> PathBuf {
    app_dir()
}

/// Проверки ядра пишут только во временную папку, что бы ни было в переменных окружения.
#[cfg(test)]
fn book_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("airoute-test-books-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn book_path(owner: u32) -> PathBuf {
    book_dir().join(format!("frozen-{owner}.json"))
}

/// Что держит этот процесс.
static HELD: Mutex<BTreeSet<(u32, i64)>> = Mutex::new(BTreeSet::new());

/// Меняет список и переписывает файл. Не записалось — список прежний.
fn note(key: (u32, i64), add: bool) -> Result<(), String> {
    let mut held = crate::lock(&HELD);
    let mut next = held.clone();
    if add {
        next.insert(key);
    } else {
        next.remove(&key);
    }
    let me = std::process::id();
    let path = book_path(me);
    if next.is_empty() {
        let _ = std::fs::remove_file(path);
    } else {
        let book = Book { owner: me, created: creation_time(me).unwrap_or_default(), held: next.iter().copied().collect() };
        let text = serde_json::to_vec(&book).map_err(|e| e.to_string())?;
        crate::owned::write_atomic(&path, &text).map_err(|e| format!("запись замороженного: {e}"))?;
    }
    *held = next;
    Ok(())
}

/// Продолжает всё из файла и удаляет его. Сколько процессов продолжено.
fn resume_book(path: &Path, book: &Book) -> usize {
    let mut resumed = 0;
    let mut left = false;
    for &(pid, created) in &book.held {
        match signal(pid, created, libc::SIGCONT) {
            Ok(()) => resumed += 1,
            // процесса уже нет или под этим номером другой: продолжать нечего
            Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH) => {}
            Err(_) => left = true,
        }
    }
    if !left {
        let _ = std::fs::remove_file(path);
    }
    resumed
}

fn read_book(path: &Path) -> Option<Book> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Отпускает замороженное владельцами, которых больше нет. Файл живого сторожа не трогается.
pub fn recover() -> usize {
    let Ok(dir) = std::fs::read_dir(book_dir()) else { return 0 };
    dir.flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("frozen-") && n.ends_with(".json")))
        .filter_map(|path| {
            let book = read_book(&path)?;
            let alive = book.owner == std::process::id() || creation_time(book.owner) == Some(book.created);
            (!alive).then(|| resume_book(&path, &book))
        })
        .sum()
}

/// «Мертвая рука»: владельца не стало (или он уже закрывает трубу) — отпустить его замороженное.
pub fn recover_owner(owner: u32) -> usize {
    let path = book_path(owner);
    read_book(&path).map_or(0, |book| resume_book(&path, &book))
}

// ---------- заморозка ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Signal,
}

impl Method {
    pub fn detect() -> Method {
        Method::Signal
    }
}

/// Замороженный процесс: стоит, пока значение живо. Умри держатель, его продолжат по записи.
pub struct Held {
    pid: u32,
    created: i64,
}

impl Held {
    pub fn thaw(self) {}

    /// Завершился или кто-то его уже продолжил.
    pub fn gone(&self) -> bool {
        info(self.pid).is_none_or(|p| p.created != self.created || !p.stopped)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let done = match signal(self.pid, self.created, libc::SIGCONT) {
            Ok(()) => true,
            Err(e) => e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ESRCH),
        };
        if done {
            let _ = note((self.pid, self.created), false);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Gone,
    NotOurs,
    Debugged,
    Failed(String),
}

pub fn hold(pid: u32, created: i64, _method: Method, check: impl FnOnce(&str, Option<&str>) -> bool) -> Result<Held, Refusal> {
    let p = info(pid).filter(|p| p.created == created && created != 0).ok_or(Refusal::Gone)?;
    match safety::check(&p, uid(), shield(), info) {
        Ok(()) => {}
        Err(Why::Debugged) => return Err(Refusal::Debugged),
        Err(_) => return Err(Refusal::NotOurs),
    }
    if !allowed(&p.image) || !check(&p.image, node_command(pid, &p.image).as_deref()) {
        return Err(Refusal::NotOurs);
    }
    // сначала запись: остановленный без записи после гибели сторожа остался бы стоять навсегда
    note((pid, created), true).map_err(Refusal::Failed)?;
    if let Err(e) = signal(pid, created, libc::SIGSTOP) {
        let _ = note((pid, created), false);
        return Err(match e.raw_os_error() {
            Some(libc::ESRCH) => Refusal::Gone,
            _ if e.kind() == io::ErrorKind::NotFound => Refusal::Gone,
            _ => Refusal::Failed(e.to_string()),
        });
    }
    let started = Instant::now();
    while info(pid).is_some_and(|p| !p.stopped) && started.elapsed() < STOP_WAIT {
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(Held { pid, created })
}

#[derive(Default)]
pub struct Scanner {}

impl Scanner {
    /// Процессы для правил. У тех, кого трогать нельзя, путь стёрт: ни одно правило их не выберет.
    pub fn scan(&mut self) -> Vec<Seen> {
        let table = table();
        let by_pid: HashMap<u32, &Proc> = table.iter().map(|p| (p.pid, p)).collect();
        let lookup = |pid| by_pid.get(&pid).map(|&p| p.clone());
        let (me, shield) = (uid(), shield());
        table
            .iter()
            .map(|p| {
                let open = p.uid == me && !shield.covers(p) && !safety::terminal_bound(p, shield, lookup);
                let image = if open { p.image.clone() } else { String::new() };
                let command = node_command(p.pid, &image);
                Seen { pid: p.pid, parent: p.parent, created: p.created, image, command }
            })
            .collect()
    }
}

/// Папка системы, программы из которой не замораживаются. Остальные системные папки закрыты правилами всегда.
pub fn system_dir() -> String {
    "/System".into()
}

// ---------- слежка за процессом ----------

/// Чужой процесс под наблюдением (kqueue NOTE_EXIT).
pub struct Watched {
    pid: u32,
    created: i64,
    queue: libc::c_int,
    ended: AtomicBool,
}

impl Watched {
    pub fn open(pid: u32) -> Option<Watched> {
        let created = creation_time(pid)?;
        // SAFETY: очередь закрывает Drop, событие описано полностью
        unsafe {
            let queue = libc::kqueue();
            if queue < 0 {
                return None;
            }
            let watched = Watched { pid, created, queue, ended: AtomicBool::new(false) };
            let mut event: libc::kevent = zeroed();
            event.ident = pid as usize;
            event.filter = libc::EVFILT_PROC;
            event.flags = libc::EV_ADD;
            event.fflags = libc::NOTE_EXIT;
            (libc::kevent(queue, &event, 1, std::ptr::null_mut(), 0, std::ptr::null()) == 0).then_some(watched)
        }
    }

    pub fn ends_within(&self, wait: Duration) -> bool {
        if self.ended.load(Ordering::SeqCst) {
            return true;
        }
        let timeout = libc::timespec { tv_sec: wait.as_secs() as _, tv_nsec: wait.subsec_nanos() as _ };
        // SAFETY: место под одно событие
        let got = unsafe {
            let mut event: libc::kevent = zeroed();
            libc::kevent(self.queue, std::ptr::null(), 0, &mut event, 1, &timeout)
        };
        if got > 0 {
            self.ended.store(true, Ordering::SeqCst);
        }
        self.ended.load(Ordering::SeqCst)
    }

    /// Код чужого (не дочернего) процесса macOS не отдаёт.
    pub fn exit_code(&self) -> Option<u32> {
        None
    }

    pub fn kill(&self) {
        if !shield().has(self.pid) {
            let _ = signal(self.pid, self.created, libc::SIGKILL);
        }
    }

    pub fn image(&self) -> String {
        image_path(self.pid)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // SAFETY: очередь своя
        unsafe { libc::close(self.queue) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freeze::rules::arguments;

    #[test]
    fn argument_buffer_is_read_without_the_environment() {
        let mut buf = 2i32.to_ne_bytes().to_vec();
        buf.extend_from_slice(b"/bin/node\0\0\0\0node\0/a b/cli.js\0SECRET=1\0");
        assert_eq!(parse_args(&buf).unwrap(), ["node", "/a b/cli.js"]);
        assert_eq!(parse_args(&[1, 0]), None);
    }

    #[test]
    fn a_command_line_reads_back_as_the_same_arguments() {
        let args: Vec<String> = ["node", "/a b/c.js", r#"say "hi""#, r"tail\", r#"a\"b"#, ""].map(String::from).to_vec();
        assert_eq!(arguments(&command_line(&args)), args);
    }

    #[test]
    fn the_barrier_lets_only_test_programs_through() {
        let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(allowed(&temp.join("airoute-test-x/app/a").to_string_lossy()));
        for other in ["/bin/sleep", "/Applications/Claude.app/Contents/MacOS/Claude", &temp.join("other/a").to_string_lossy()] {
            assert!(!allowed(other), "{other}");
        }
    }

    #[test]
    fn signals_never_reach_self_parents_or_the_system() {
        for pid in [0, 1, std::process::id(), std::os::unix::process::parent_id(), u32::MAX] {
            let created = creation_time(pid).unwrap_or(1);
            assert!(signal(pid, created, 0).is_err(), "{pid}");
            assert!(hold(pid, created, Method::Signal, |_, _| true).is_err(), "{pid}");
        }
        assert!(shield().has(std::process::id()) && shield().has(std::os::unix::process::parent_id()));
    }

    use crate::freeze::testing_mac::Folder;

    fn take(pid: u32, created: i64) -> Result<Held, Refusal> {
        hold(pid, created, Method::Signal, |_, _| true)
    }

    fn booked(pid: u32) -> bool {
        read_book(&book_path(std::process::id())).is_some_and(|b| b.held.iter().any(|h| h.0 == pid))
    }

    #[test]
    fn a_held_program_stands_is_written_down_and_goes_on_after() {
        let folder = Folder::new();
        let dummy = folder.dummy("app/a");
        let held = take(dummy.pid(), dummy.created()).ok().unwrap();
        assert!(!dummy.runs() && info(dummy.pid()).unwrap().stopped);
        assert!(booked(dummy.pid()) && !held.gone());
        held.thaw();
        assert!(dummy.runs() && !booked(dummy.pid()));

        // продолжил кто-то другой: держать больше нечего, следующий проход заморозит снова
        let held = take(dummy.pid(), dummy.created()).ok().unwrap();
        signal(dummy.pid(), dummy.created(), libc::SIGCONT).unwrap();
        assert!(dummy.runs() && held.gone());
        drop(held);
        assert!(!booked(dummy.pid()));
    }

    #[test]
    fn a_reused_number_a_failed_check_and_a_foreign_path_are_left_running() {
        let folder = Folder::new();
        let dummy = folder.dummy("app/a");
        assert_eq!(take(dummy.pid(), dummy.created() + 1).err(), Some(Refusal::Gone), "номер уже другого процесса");
        assert_eq!(hold(dummy.pid(), dummy.created(), Method::Signal, |_, _| false).err(), Some(Refusal::NotOurs));
        assert!(dummy.runs() && !booked(dummy.pid()));
        // свой же потомок, но не из папки проверок: предохранитель отладочной сборки
        let mut sleep = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let created = creation_time(sleep.id()).unwrap();
        assert_eq!(take(sleep.id(), created).err(), Some(Refusal::NotOurs));
        assert!(signal(sleep.id(), created, libc::SIGSTOP).is_err());
        sleep.kill().unwrap();
        sleep.wait().unwrap();
    }

    #[test]
    fn what_someone_else_stopped_is_not_ours_to_continue() {
        let folder = Folder::new();
        let dummy = folder.dummy("app/a");
        signal(dummy.pid(), dummy.created(), libc::SIGSTOP).unwrap();
        while !info(dummy.pid()).unwrap().stopped {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(take(dummy.pid(), dummy.created()).err(), Some(Refusal::NotOurs));
        assert!(!dummy.runs(), "осталась стоять");
    }

    #[test]
    fn a_program_in_a_terminal_is_not_stopped() {
        let folder = Folder::new();
        let dummy = folder.dummy_in_terminal("app/a");
        assert!(info(dummy.pid()).unwrap().tty);
        assert_eq!(take(dummy.pid(), dummy.created()).err(), Some(Refusal::NotOurs));
        assert!(dummy.runs());
        let seen = Scanner::default().scan();
        assert_eq!(seen.iter().find(|p| p.pid == dummy.pid()).unwrap().image, "");
    }

    /// Владельца записи нет: остановленное продолжается, файл убирается. Запись живого не трогается.
    #[test]
    fn what_a_dead_owner_left_is_resumed() {
        let folder = Folder::new();
        let dummy = folder.dummy("app/a");
        let mut owner = folder.dummy("owner/a");
        let (id, created) = (owner.pid(), owner.created());
        signal(dummy.pid(), dummy.created(), libc::SIGSTOP).unwrap();
        let book = Book { owner: id, created, held: vec![(dummy.pid(), dummy.created()), (u32::MAX, 1)] };
        std::fs::write(book_path(id), serde_json::to_vec(&book).unwrap()).unwrap();
        recover();
        assert!(!dummy.runs() && book_path(id).exists(), "владелец жив");
        signal(id, created, libc::SIGKILL).unwrap();
        assert!(owner.ends_within(Duration::from_secs(5)));
        recover();
        assert!(dummy.runs() && !book_path(id).exists());
    }

    #[test]
    fn the_end_of_a_watched_process_is_noticed() {
        let folder = Folder::new();
        let mut dummy = folder.dummy("app/a");
        let watched = Watched::open(dummy.pid()).unwrap();
        assert!(!watched.ends_within(Duration::ZERO));
        assert!(watched.image().ends_with("/app/a"));
        watched.kill();
        assert!(watched.ends_within(Duration::from_secs(5)) && watched.ends_within(Duration::ZERO));
        assert!(dummy.ends_within(Duration::from_secs(5)));
    }

    #[test]
    fn the_table_sees_this_process() {
        let me = table().into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert_eq!(me.parent, std::os::unix::process::parent_id());
        assert_eq!(me.uid, uid());
        assert!(me.image.contains("airoute") && !me.stopped && !me.traced, "{}", me.image);
        assert!(me.created > crate::platform::FILETIME_UNIX_EPOCH);
    }
}
