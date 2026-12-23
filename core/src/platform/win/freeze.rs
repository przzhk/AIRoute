//! Заморозка средствами ядра. Держится, пока открыт описатель объекта у того, кто заморозил: его сбой, «Снять задачу»
//! и выключение размораживают всё без нашего участия. NtSuspendProcess так не делает, поэтому не используется.
//!
//! Windows 11 — объект смены состояния процесса (NtCreateProcessStateChange): стоят и новые потоки, чужое
//! «продолжить» не действует. Windows 10 — объект отладки без «убить при закрытии» (NtDebugActiveProcess напрямую,
//! не DebugActiveProcess). Какой способ есть, видно по тому, есть ли функция в ntdll.

use super::super::KnownApp;
use super::discover::{candidates, entries, launchable, local_app_data, store_logo_dirs};
use super::process::{image_of, table, Entry};
use super::util::wide;
use crate::freeze::rules::Seen;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::{s, w, Owned, PCWSTR};
use windows::Win32::Foundation::{E_ACCESSDENIED, FILETIME, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Security::{
    EqualSid, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TokenUser, PSID, TOKEN_INFORMATION_CLASS,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::GetWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, IsProcessCritical, OpenProcess, OpenProcessToken, SetProcessShutdownParameters,
    TerminateProcess, WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SUSPEND_RESUME,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG, WINDOW_EX_STYLE, WM_ENDSESSION, WM_QUERYENDSESSION,
    WNDCLASSW, WS_OVERLAPPED,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    StateChange,
    Debug,
}

type Status = i32;
const STATUS_PORT_ALREADY_SET: Status = 0xC000_0048_u32 as i32;

/// Функция ntdll, которой на этой Windows может не быть.
fn nt<F: Copy>(name: windows::core::PCSTR) -> Option<F> {
    // SAFETY: ntdll загружена всегда; тип функции задаёт вызывающий по её описанию
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let address = GetProcAddress(ntdll, name)?;
        Some(std::mem::transmute_copy(&address))
    }
}

type CreateStateChange = unsafe extern "system" fn(*mut HANDLE, u32, *const c_void, HANDLE, u64) -> Status;
type ChangeState = unsafe extern "system" fn(HANDLE, HANDLE, u32, *const c_void, usize, u64) -> Status;
type CreateDebugObject = unsafe extern "system" fn(*mut HANDLE, u32, *const ObjectAttributes, u32) -> Status;
type WithDebugObject = unsafe extern "system" fn(HANDLE, HANDLE) -> Status;
type QueryProcess = unsafe extern "system" fn(HANDLE, i32, *mut c_void, u32, *mut u32) -> Status;

#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: *const c_void,
    name: *const c_void,
    attributes: u32,
    security: *const c_void,
    quality: *const c_void,
}

impl Method {
    pub fn detect() -> Method {
        match (nt::<CreateStateChange>(s!("NtCreateProcessStateChange")), nt::<ChangeState>(s!("NtChangeProcessState"))) {
            (Some(_), Some(_)) => Method::StateChange,
            _ => Method::Debug,
        }
    }

    fn rights(self) -> PROCESS_ACCESS_RIGHTS {
        let both = PROCESS_SUSPEND_RESUME | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        match self {
            Method::StateChange => both | PROCESS_SET_INFORMATION,
            Method::Debug => both,
        }
    }
}

/// Замороженный процесс. Пока значение живо, он стоит; `thaw` или закрытие описателя отпускают его один раз.
pub struct Held {
    process: Owned<HANDLE>,
    object: Owned<HANDLE>,
    method: Method,
}

// описатели не привязаны к потоку
unsafe impl Send for Held {}

impl Held {
    /// Отпускает. Неудача не важна: закрытие объекта следом отпустит всё равно.
    pub fn thaw(self) {
        // SAFETY: оба описателя свои и открыты
        unsafe {
            match self.method {
                Method::StateChange => {
                    if let Some(change) = nt::<ChangeState>(s!("NtChangeProcessState")) {
                        change(*self.object, *self.process, 1, std::ptr::null(), 0, 0);
                    }
                }
                Method::Debug => {
                    if let Some(remove) = nt::<WithDebugObject>(s!("NtRemoveProcessDebug")) {
                        remove(*self.process, *self.object);
                    }
                }
            }
        }
    }

    /// Процесс завершают или уже завершили. Под отладкой он не исчезнет, пока объект открыт: его надо отпустить.
    pub fn gone(&self) -> bool {
        // PROCESS_EXTENDED_BASIC_INFORMATION: восьмое поле — признаки, 4 — IsProcessDeleting
        let mut info = [0u64; 8];
        info[0] = 64;
        let Some(query) = nt::<QueryProcess>(s!("NtQueryInformationProcess")) else { return false };
        // SAFETY: буфер нужного размера, описатель свой
        let status = unsafe { query(*self.process, 0, info.as_mut_ptr().cast(), 64, std::ptr::null_mut()) };
        status == 0 && info[7] & 4 != 0
    }
}

/// Почему процесс не заморожен.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Его уже нет, или номер достался другому процессу.
    Gone,
    /// Чужой пользователь, права выше наших, системный процесс или не подошёл под правило при проверке.
    NotOurs,
    /// К нему уже подключён отладчик (только способ Debug): остаётся работать.
    Debugged,
    Failed(String),
}

/// Замораживает процесс `pid`, созданный в `created`. Всё, что решает, проверяется по тому же описателю, которым
/// потом замораживают: номер мог достаться другому процессу за это время. `check` получает путь exe и командную
/// строку (только у node.exe).
pub fn hold(pid: u32, created: i64, method: Method, check: impl FnOnce(&str, Option<&str>) -> bool) -> Result<Held, Refusal> {
    if pid == std::process::id() || pid <= 4 {
        return Err(Refusal::NotOurs);
    }
    // SAFETY: описатели закрывает Owned
    unsafe {
        // отказ в доступе — права выше наших: такие не замораживаются и заново не проверяются
        let process = OpenProcess(method.rights(), false, pid).map_err(|e| if e.code() == E_ACCESSDENIED { Refusal::NotOurs } else { Refusal::Gone })?;
        let process = Owned::new(process);
        if creation_time(*process) != Some(created) {
            return Err(Refusal::Gone);
        }
        let image = image_of(*process);
        let command = node_command(*process, &image);
        let mut critical = Default::default();
        if image.is_empty() || !dummy_only(&image) || !own_kind(*process) || IsProcessCritical(*process, &mut critical).is_err() || critical.as_bool() {
            return Err(Refusal::NotOurs);
        }
        if !check(&image, command.as_deref()) {
            return Err(Refusal::NotOurs);
        }
        let mut object = HANDLE::default();
        match method {
            Method::StateChange => {
                let create = nt::<CreateStateChange>(s!("NtCreateProcessStateChange")).ok_or_else(|| Refusal::Failed("нет NtCreateProcessStateChange".into()))?;
                let change = nt::<ChangeState>(s!("NtChangeProcessState")).ok_or_else(|| Refusal::Failed("нет NtChangeProcessState".into()))?;
                succeeded("NtCreateProcessStateChange", create(&mut object, 0x1F0001, std::ptr::null(), *process, 0))?;
                let object = Owned::new(object);
                succeeded("NtChangeProcessState", change(*object, *process, 0, std::ptr::null(), 0, 0))?;
                Ok(Held { process, object, method })
            }
            Method::Debug => {
                let create = nt::<CreateDebugObject>(s!("NtCreateDebugObject")).ok_or_else(|| Refusal::Failed("нет NtCreateDebugObject".into()))?;
                let attach = nt::<WithDebugObject>(s!("NtDebugActiveProcess")).ok_or_else(|| Refusal::Failed("нет NtDebugActiveProcess".into()))?;
                let attributes = ObjectAttributes {
                    length: size_of::<ObjectAttributes>() as u32,
                    root: std::ptr::null(),
                    name: std::ptr::null(),
                    attributes: 0,
                    security: std::ptr::null(),
                    quality: std::ptr::null(),
                };
                // признаки 0: без DEBUG_KILL_ON_CLOSE, иначе сбой сторожа закрыл бы программу пользователя
                succeeded("NtCreateDebugObject", create(&mut object, 0x1F000F, &attributes, 0))?;
                let object = Owned::new(object);
                match attach(*process, *object) {
                    STATUS_PORT_ALREADY_SET => Err(Refusal::Debugged),
                    status => succeeded("NtDebugActiveProcess", status).map(|()| Held { process, object, method }),
                }
            }
        }
    }
}

fn succeeded(call: &str, status: Status) -> Result<(), Refusal> {
    if status >= 0 {
        Ok(())
    } else {
        Err(Refusal::Failed(format!("{call}: {status:#010x}")))
    }
}

/// В отладочной сборке и в тестах замораживаются только подставные программы самих тестов: exe в папке
/// `airoute-test…` внутри временной. Ни правило, ни ошибка в нём до настоящей программы отсюда не дотянутся.
#[cfg(any(test, debug_assertions))]
fn dummy_only(image: &str) -> bool {
    let image = crate::freeze::rules::normal(image);
    let temp = std::env::temp_dir();
    let temps = [Some(temp.clone()), std::fs::canonicalize(&temp).ok()];
    temps.into_iter().flatten().any(|t| image.starts_with(&format!("{}\\", crate::freeze::rules::normal(&t.to_string_lossy())))) && image.contains("\\airoute-test")
}

#[cfg(not(any(test, debug_assertions)))]
fn dummy_only(_image: &str) -> bool {
    true
}

/// FILETIME создания процесса.
pub fn creation_time(process: HANDLE) -> Option<i64> {
    let (mut created, mut exited, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: все четыре значения принадлежат вызову
    unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) }.ok()?;
    Some((i64::from(created.dwHighDateTime) << 32) | i64::from(created.dwLowDateTime))
}

/// Тот же пользователь, что и мы, и права не выше наших.
fn own_kind(process: HANDLE) -> bool {
    // SAFETY: псевдоописатель своего процесса закрывать не нужно
    let me = unsafe { GetCurrentProcess() };
    let (Some(user), Some(my_user)) = (token_info(process, TokenUser), token_info(me, TokenUser)) else { return false };
    let (Some(level), Some(my_level)) = (integrity(process), integrity(me)) else { return false };
    // SAFETY: буферы заполнены GetTokenInformation и живут до конца вызова
    let same = unsafe { EqualSid((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid, (*my_user.as_ptr().cast::<TOKEN_USER>()).User.Sid) }.is_ok();
    same && level <= my_level
}

/// Буфер из u64, чтобы структура в нём лежала выровненной.
fn token_info(process: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    // SAFETY: описатель закрывает Owned, размер буфера передан вместе с ним
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let token = Owned::new(token);
        let mut buf = vec![0u64; 64];
        let mut need = 0;
        GetTokenInformation(*token, class, Some(buf.as_mut_ptr().cast()), (buf.len() * 8) as u32, &mut need).ok()?;
        Some(buf)
    }
}

fn integrity(process: HANDLE) -> Option<u32> {
    let buf = token_info(process, TokenIntegrityLevel)?;
    // SAFETY: в буфере TOKEN_MANDATORY_LABEL, его SID указывает внутрь того же буфера
    unsafe {
        let sid: PSID = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        Some(*GetSidSubAuthority(sid, u32::from(count.checked_sub(1)?)))
    }
}

/// Командная строка node.exe: по ней узнаётся, какой скрипт он выполняет. Для других программ не нужна.
fn node_command(process: HANDLE, image: &str) -> Option<String> {
    if !image.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("node.exe")) {
        return None;
    }
    command_line(process)
}

fn command_line(process: HANDLE) -> Option<String> {
    /// ProcessCommandLineInformation: UNICODE_STRING и сразу за ней сами знаки.
    const COMMAND_LINE: i32 = 60;
    let query = nt::<QueryProcess>(s!("NtQueryInformationProcess"))?;
    let mut buf = vec![0u64; 8 * 1024 + 2];
    // SAFETY: размер буфера передан вместе с ним; указатель в ответе ведёт внутрь буфера
    unsafe {
        let mut need = 0;
        if query(process, COMMAND_LINE, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need) < 0 {
            return None;
        }
        let length = usize::from(*buf.as_ptr().cast::<u16>()) / 2;
        let text = buf[1] as *const u16;
        (!text.is_null()).then(|| String::from_utf16_lossy(std::slice::from_raw_parts(text, length)))
    }
}

/// Процессы своего сеанса с путями. Путь и командная строка спрашиваются один раз за жизнь процесса.
#[derive(Default)]
pub struct Scanner {
    buf: Vec<u64>,
    known: HashMap<(u32, i64), (String, Option<String>)>,
}

impl Scanner {
    pub fn scan(&mut self) -> Vec<Seen> {
        let all = table(&mut self.buf);
        let me = std::process::id();
        let Some(session) = all.iter().find(|e| e.pid == me).map(|e| e.session) else { return vec![] };
        let mut known = HashMap::with_capacity(self.known.len());
        let seen = all
            .into_iter()
            .filter(|e| e.session == session && e.pid > 4)
            .map(|e| {
                let key = (e.pid, e.created);
                let (image, command) = self.known.remove(&key).unwrap_or_else(|| ask(&e));
                known.insert(key, (image.clone(), command.clone()));
                Seen { pid: e.pid, parent: e.parent, created: e.created, image, command }
            })
            .collect();
        self.known = known;
        seen
    }
}

fn ask(entry: &Entry) -> (String, Option<String>) {
    // SAFETY: описатель закрывает Owned
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.pid) else { return Default::default() };
        let process = Owned::new(process);
        let image = image_of(*process);
        let command = node_command(*process, &image);
        (image, command)
    }
}

/// Папка самой Windows: всё в ней не замораживается никогда.
pub fn windows_dir() -> String {
    let mut buf = [0u16; 260];
    // SAFETY: размер буфера передан вместе с ним
    let n = unsafe { GetWindowsDirectoryW(Some(&mut buf)) } as usize;
    if n == 0 || n >= buf.len() {
        return r"C:\Windows".into();
    }
    String::from_utf16_lossy(&buf[..n])
}

/// Мс работы компьютера без времени сна: проснувшийся ноутбук не выглядит как долгое молчание.
pub fn awake_ms() -> u64 {
    windows::core::link!("kernel32.dll" "system" fn QueryUnbiasedInterruptTime(time: *mut u64) -> i32);
    let mut time = 0;
    // SAFETY: значение принадлежит вызову
    unsafe { QueryUnbiasedInterruptTime(&mut time) };
    time / 10_000
}

/// Папки, где по обнаружению стоит программа с окном: exe в известных местах и записях об установке, пакеты Store.
/// Запущенные процессы не смотрим: тёзкой программы с окном бывает программа для терминала.
pub fn install_dirs(app: &KnownApp) -> Vec<PathBuf> {
    let entries = entries();
    let local = local_app_data();
    let named = |exe: &PathBuf| exe.file_name().is_some_and(|n| app.exes.iter().any(|x| n.to_string_lossy().eq_ignore_ascii_case(x)));
    let mut dirs: Vec<PathBuf> = candidates(app, std::iter::empty(), &local, &entries)
        .filter_map(|path| launchable(&path))
        .filter(named)
        .filter_map(|exe| exe.parent().map(PathBuf::from))
        .collect();
    dirs.extend(store_logo_dirs(app));
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Чужой процесс по открытому описателю: дождаться, узнать код выхода, завершить. Пока описатель открыт,
/// номер никому не достанется.
pub struct Watched(Owned<HANDLE>);

// описатель не привязан к потоку
unsafe impl Send for Watched {}
unsafe impl Sync for Watched {}

impl Watched {
    pub fn open(pid: u32) -> Option<Watched> {
        // SAFETY: описатель закрывает Owned
        unsafe {
            let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
            let process = OpenProcess(rights | PROCESS_TERMINATE, false, pid).or_else(|_| OpenProcess(rights, false, pid)).ok()?;
            Some(Watched(Owned::new(process)))
        }
    }

    /// true — процесс завершился за это время.
    pub fn ends_within(&self, wait: Duration) -> bool {
        let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: описатель свой и открыт
        unsafe { WaitForSingleObject(*self.0, ms) == WAIT_OBJECT_0 }
    }

    /// Код выхода завершившегося процесса.
    pub fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: значение принадлежит вызову
        unsafe { GetExitCodeProcess(*self.0, &mut code) }.ok()?;
        self.ends_within(Duration::ZERO).then_some(code)
    }

    pub fn kill(&self) {
        // SAFETY: описатель свой и открыт
        let _ = unsafe { TerminateProcess(*self.0, 1) };
    }

    /// Путь exe; читать, пока процесс жив.
    pub fn image(&self) -> String {
        image_of(*self.0)
    }
}

/// Windows спрашивает процессы о конце сеанса по очереди, с большего уровня: сторож должен разморозить программы
/// раньше, чем их спросят, иначе замороженное окно задержало бы выключение.
pub fn ask_first_at_shutdown() {
    // SAFETY: значения из разрешённого приложениям диапазона
    let _ = unsafe { SetProcessShutdownParameters(0x3FF, 0) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionEnd {
    /// Windows спрашивает, можно ли закончить сеанс.
    Asked,
    /// Выход отменили.
    Cancelled,
    Ending,
}

/// Класс невидимого окна сторожа: окнам только для сообщений Windows о конце сеанса не сообщает.
pub const GUARD_WINDOW: &str = "AIRouteGuard";

static SESSION: OnceLock<Box<dyn Fn(SessionEnd) + Send + Sync>> = OnceLock::new();

/// Вызывает `f` о конце сеанса, начиная с вопроса о нём. Действует один вызов на процесс.
pub fn on_session(f: impl Fn(SessionEnd) + Send + Sync + 'static) {
    if SESSION.set(Box::new(f)).is_err() {
        return;
    }
    std::thread::spawn(|| {
        let name = wide(GUARD_WINDOW);
        let class = WNDCLASSW { lpfnWndProc: Some(session_proc), lpszClassName: PCWSTR(name.as_ptr()), ..Default::default() };
        // SAFETY: класс и окно живут до конца процесса, окно обслуживает этот же поток
        unsafe {
            RegisterClassW(&class);
            if CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WS_OVERLAPPED, 0, 0, 0, 0, None, None, None, None).is_err() {
                return;
            }
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    });
}

unsafe extern "system" fn session_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let tell = |what| {
        if let Some(f) = SESSION.get() {
            f(what)
        }
    };
    match message {
        WM_QUERYENDSESSION => {
            tell(SessionEnd::Asked);
            LRESULT(1)
        }
        WM_ENDSESSION => {
            tell(if wparam.0 != 0 { SessionEnd::Ending } else { SessionEnd::Cancelled });
            LRESULT(0)
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freeze::testing::{Dummy, Folder};

    fn any(_: &str, _: Option<&str>) -> bool {
        true
    }

    fn freeze(d: &Dummy, method: Method) -> Result<Held, Refusal> {
        hold(d.pid(), d.created(), method, any)
    }

    /// Обе ветки, на этой Windows есть обе: стоит после заморозки, идёт после разморозки и после одного закрытия.
    #[test]
    fn frozen_until_thawed_or_dropped() {
        assert_eq!(Method::detect(), Method::StateChange, "проверка рассчитана на Windows 11");
        let folder = Folder::new();
        let d = folder.dummy("a.exe");
        for method in [Method::StateChange, Method::Debug] {
            assert!(d.runs(), "{method:?}: до заморозки");
            let held = freeze(&d, method).unwrap();
            assert!(!d.runs(), "{method:?}: заморожен");
            assert!(!held.gone());
            held.thaw();
            assert!(d.runs(), "{method:?}: разморожен");
            let held = freeze(&d, method).unwrap();
            assert!(!d.runs());
            drop(held);
            assert!(d.runs(), "{method:?}: закрытие описателя отпускает само");
        }
    }

    #[test]
    fn a_reused_number_or_a_failed_check_freezes_nothing() {
        let folder = Folder::new();
        let d = folder.dummy("a.exe");
        let method = Method::detect();
        assert_eq!(hold(d.pid(), d.created() + 1, method, any).err(), Some(Refusal::Gone), "другое время создания");
        assert_eq!(hold(d.pid(), d.created(), method, |_, _| false).err(), Some(Refusal::NotOurs));
        assert_eq!(hold(std::process::id(), 0, method, any).err(), Some(Refusal::NotOurs), "себя не замораживаем");
        let mut seen = String::new();
        let held = hold(d.pid(), d.created(), method, |image, command| {
            (seen, _) = (image.to_string(), assert_eq!(command, None));
            false
        });
        assert!(held.is_err() && seen.ends_with(r"\a.exe"), "{seen}");
        assert!(d.runs());
    }

    /// Ограда отладочной сборки: чужую программу не заморозить никаким правилом.
    #[test]
    fn a_test_build_freezes_only_its_own_dummies() {
        let folder = Folder::named("other-");
        let d = folder.dummy("a.exe");
        assert_eq!(freeze(&d, Method::detect()).err(), Some(Refusal::NotOurs));
        assert!(d.runs());
    }

    #[test]
    fn a_program_under_a_debugger_is_left_running() {
        let folder = Folder::new();
        let d = folder.dummy("a.exe");
        let first = freeze(&d, Method::Debug).unwrap();
        assert_eq!(freeze(&d, Method::Debug).err(), Some(Refusal::Debugged));
        first.thaw();
        assert!(d.runs());
    }

    #[test]
    fn a_program_ended_while_frozen_is_noticed() {
        let folder = Folder::new();
        for method in [Method::StateChange, Method::Debug] {
            let mut d = folder.dummy("a.exe");
            let held = freeze(&d, method).unwrap();
            d.kill_without_waiting();
            assert!((0..100).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(5));
                held.gone()
            }), "{method:?}");
            drop(held);
            assert!(d.ends_within(std::time::Duration::from_secs(3)), "{method:?}: после закрытия процесс исчезает");
        }
    }

    #[test]
    fn the_scan_sees_paths_and_the_script_of_node() {
        let folder = Folder::new();
        let d = folder.dummy("node.exe");
        let mut scanner = Scanner::default();
        for _ in 0..2 {
            let seen = scanner.scan();
            let it = seen.iter().find(|p| p.pid == d.pid()).expect("свой процесс виден");
            assert_eq!((it.created, it.parent), (d.created(), std::process::id()));
            assert!(it.image.to_lowercase().ends_with(r"\node.exe"), "{}", it.image);
            assert!(it.command.as_deref().is_some_and(|c| c.contains("dummy_body")), "{:?}", it.command);
            let me = seen.iter().find(|p| p.pid == std::process::id()).unwrap();
            assert_eq!(me.command, None, "командная строка нужна только у node");
        }
    }

    #[test]
    fn time_does_not_go_back() {
        let a = awake_ms();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert!((20..5_000).contains(&(awake_ms() - a)));
        assert!(!windows_dir().is_empty());
    }
}
