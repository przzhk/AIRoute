//! Процессы: какие программы запущены, где лежит их exe, как их закрыть.

use super::super::{KnownApp, APPS};
use super::freeze::creation_time;
use super::util::from_wide;
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};
use windows::core::{Owned, BOOL, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

windows::core::link!("kernel32.dll" "system" fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32);

/// Сеанс Windows, в котором идёт процесс.
fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: значение принадлежит вызову
    (unsafe { ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

/// Один снимок всех процессов: номер и имя файла. Вторым — как узнать сеанс процесса (в тестах подменяется).
pub(super) struct Snapshot(Vec<(u32, String)>, fn(u32) -> Option<u32>);

impl Snapshot {
    pub(super) fn take() -> Snapshot {
        let mut out = vec![];
        // SAFETY: снимок закрывает Owned, размер записи указан до первого чтения
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return Snapshot(out, session_of) };
            let snapshot = Owned::new(snapshot);
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut next = Process32FirstW(*snapshot, &mut e);
            while next.is_ok() {
                out.push((e.th32ProcessID, from_wide(&e.szExeFile)));
                next = Process32NextW(*snapshot, &mut e);
            }
        }
        Snapshot(out, session_of)
    }

    fn named<'a>(&'a self, exe: &'a str) -> impl Iterator<Item = u32> + 'a {
        self.0.iter().filter(move |(_, name)| name.eq_ignore_ascii_case(exe)).map(|&(pid, _)| pid)
    }

    /// Номера процессов, чьё имя файла подходит под `wanted`.
    pub(super) fn pids(&self, wanted: impl Fn(&str) -> bool) -> Vec<u32> {
        self.0.iter().filter(|(_, name)| wanted(name)).map(|&(pid, _)| pid).collect()
    }

    fn processes<'a>(&'a self, app: &'a KnownApp) -> impl Iterator<Item = u32> + 'a {
        // при быстрой смене пользователей та же программа открыта и у другого: закрыть её нельзя, и она не наша
        let own = (self.1)(std::process::id());
        let mine = app.exes.iter().flat_map(|exe| self.named(exe)).filter(move |&pid| (self.1)(pid) == own);
        mine.filter(|&pid| !app.cli_namesake || is_desktop(&image_path(pid)))
    }

    /// Все процессы программы, под любым из её имён.
    pub(super) fn of(&self, app: &KnownApp) -> Vec<u32> {
        self.processes(app).collect()
    }

    pub(super) fn runs(&self, app: &KnownApp) -> bool {
        self.processes(app).next().is_some()
    }
}

/// Программа с окном собрана на Electron: рядом с exe лежит resources\app.asar. У Claude Code и Codex CLI его нет,
/// где бы они ни стояли. Если путь узнать нельзя, процесс не считаем программой и не закрываем.
pub(super) fn is_desktop(exe: &str) -> bool {
    Path::new(exe).parent().is_some_and(|dir| dir.join(r"resources\app.asar").is_file())
}

/// Процесс со временем создания и родителем: Toolhelp их не даёт, а без времени создания номер не значит ничего.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub pid: u32,
    pub parent: u32,
    /// FILETIME создания.
    pub created: i64,
    pub session: u32,
}

windows::core::link!("ntdll.dll" "system" fn NtQuerySystemInformation(class: i32, out: *mut std::ffi::c_void, len: u32, ret: *mut u32) -> i32);

const SYSTEM_PROCESS_INFORMATION: i32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

/// Все процессы одним запросом (несколько миллисекунд). `buf` переиспользуется между опросами. Имён здесь нет:
/// процесс опознаётся по полному пути, который спрашивают по описателю.
/// Пусто, если Windows не ответила.
pub(super) fn table(buf: &mut Vec<u64>) -> Vec<Entry> {
    // смещения записи SYSTEM_PROCESS_INFORMATION на 64-разрядной Windows
    const _: () = assert!(size_of::<usize>() == 8);
    buf.resize(buf.len().max(64 * 1024), 0);
    loop {
        let mut need = 0;
        let len = u32::try_from(buf.len() * 8).unwrap_or(u32::MAX);
        // SAFETY: размер буфера передан вместе с ним
        match unsafe { NtQuerySystemInformation(SYSTEM_PROCESS_INFORMATION, buf.as_mut_ptr().cast(), len, &mut need) } {
            0 => break,
            // процессы успели прибавиться: берём с запасом
            STATUS_INFO_LENGTH_MISMATCH => buf.resize((need as usize / 8).max(buf.len()) + 8192, 0),
            _ => return vec![],
        }
    }
    let base = buf.as_ptr().cast::<u8>();
    let mut out = Vec::with_capacity(512);
    let mut at = 0;
    loop {
        // SAFETY: ядро заполнило буфер цепочкой записей, имя лежит в нём же; чтения без требований к выравниванию
        unsafe {
            let entry = base.add(at);
            let u32_at = |offset: usize| entry.add(offset).cast::<u32>().read_unaligned();
            let u64_at = |offset: usize| entry.add(offset).cast::<u64>().read_unaligned();
            out.push(Entry { pid: u64_at(80) as u32, parent: u64_at(88) as u32, created: u64_at(32) as i64, session: u32_at(100) });
            match u32_at(0) {
                0 => return out,
                next => at += next as usize,
            }
        }
    }
}

/// Полный путь к exe процесса; пусто, если Windows не разрешает его узнать.
pub(super) fn image_path(pid: u32) -> String {
    // SAFETY: описатель закрывает Owned
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let process = Owned::new(process);
        image_of(*process)
    }
}

/// То же по открытому описателю: путь именно того процесса, который держим.
pub(super) fn image_of(process: HANDLE) -> String {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: размер буфера передан вместе с ним
    if unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n) }.is_err() {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Открывает процессы: пока описатель открыт, их номера не достанутся никому другому.
fn open(pids: &[u32]) -> Vec<Owned<HANDLE>> {
    // SAFETY: описатель закрывает Owned
    let one = |&pid: &u32| unsafe { Some(Owned::new(OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid).ok()?)) };
    pids.iter().filter_map(one).collect()
}

fn end(processes: &[Owned<HANDLE>]) {
    for process in processes {
        // SAFETY: описатель открыт до конца вызова
        let _ = unsafe { TerminateProcess(**process, 0) };
    }
    for process in processes {
        // SAFETY: описатель открыт до конца вызова
        unsafe { WaitForSingleObject(**process, 3000) };
    }
}

/// Завершает процессы и ждёт каждый до трёх секунд. Закрылись ли все, проверяет вызывающий новым снимком.
/// Сначала завершаются все, потом ждём: замороженный под отладкой (Windows 10) исчезает, только когда сторож это
/// заметит, и ждать по одному было бы долго. Размораживать перед этим не нужно.
pub(super) fn kill(pids: &[u32]) {
    end(&open(pids));
}

/// Просит видимые окна этих процессов закрыться, как крестиком. false — просить было некого.
fn ask_to_close(pids: &[u32]) -> bool {
    struct Ask<'a> {
        pids: &'a [u32],
        asked: bool,
    }
    unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
        // SAFETY: data указывает на Ask, живущий всё время перечисления
        unsafe {
            let ask = &mut *(data.0 as *mut Ask);
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            if ask.pids.contains(&pid) && IsWindowVisible(window).as_bool() {
                ask.asked |= PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
            }
        }
        true.into()
    }
    let mut ask = Ask { pids, asked: false };
    // SAFETY: перечисление заканчивается до выхода из функции
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut ask as *mut Ask as isize)) };
    ask.asked
}

/// Закрывает по-хорошему: просит окна закрыться и ждёт до `wait`, чтобы программа успела сохранить своё.
/// Что осталось (в том числе спрятавшееся в трей), завершает.
pub(super) fn close(pids: &[u32], wait: Duration) {
    let processes = open(pids);
    if ask_to_close(pids) {
        let until = Instant::now() + wait;
        for process in &processes {
            let left = until.saturating_duration_since(Instant::now());
            // SAFETY: описатель открыт до конца вызова
            unsafe { WaitForSingleObject(**process, left.as_millis() as u32) };
        }
    }
    end(&processes);
}

/// Когда запущены эти процессы (FILETIME).
fn starts(pids: impl Iterator<Item = u32>) -> Vec<i64> {
    // SAFETY: описатель закрывает Owned
    let one = |pid| unsafe { creation_time(*Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?)) };
    pids.filter_map(one).collect()
}

/// Когда запущены процессы программы.
pub fn app_starts(app: &KnownApp) -> Vec<i64> {
    starts(Snapshot::take().of(app).into_iter())
}

/// То же для своих (того же сеанса Windows) процессов, чьё имя файла подходит под `wanted`.
pub fn process_starts(wanted: impl Fn(&str) -> bool) -> Vec<i64> {
    let own = session_of(std::process::id());
    starts(Snapshot::take().pids(wanted).into_iter().filter(|&pid| session_of(pid) == own))
}

/// Какие из известных программ сейчас запущены.
pub fn running_apps() -> HashSet<&'static str> {
    let snapshot = Snapshot::take();
    APPS.iter().filter(|a| snapshot.runs(a)).map(|a| a.id).collect()
}

/// Ждёт, пока закроются другие копии этого же exe, а не успевшие за wait завершает.
/// true — все закрылись сами.
pub fn wait_own_copies(wait: Duration) -> bool {
    let Ok(me) = std::env::current_exe() else { return true };
    wait_copies(&me, wait)
}

/// То же для программы по пути `exe`: сторожа, например, убирает деинсталлятор.
pub fn wait_copies(exe: &Path, wait: Duration) -> bool {
    let name = exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mine = exe.to_string_lossy().into_owned();
    let others = || -> Vec<u32> {
        let snapshot = Snapshot::take();
        snapshot.named(&name).filter(|&pid| pid != std::process::id() && image_path(pid).eq_ignore_ascii_case(&mine)).collect()
    };
    let started = Instant::now();
    loop {
        let left = others();
        if left.is_empty() {
            return true;
        }
        if started.elapsed() >= wait {
            kill(&left);
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    #[test]
    fn the_table_knows_parent_session_and_creation_time() {
        let mut buf = vec![];
        let d = tempfile::tempdir().unwrap();
        let mut child = run_copy(d.path(), "airoute-test-table.exe");
        let all = table(&mut buf);
        let of = |pid: u32| all.iter().find(|e| e.pid == pid).cloned();
        let (me, it) = (of(std::process::id()).unwrap(), of(child.id()).unwrap());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!((it.parent, it.session), (me.pid, me.session));
        assert!(it.created >= me.created && me.created > 0);
        assert!(!table(&mut buf).iter().any(|e| e.pid == it.pid && e.created == it.created), "завершённый пропал из списка");
    }

    /// Имя, которого нет ни у одной настоящей программы: тест не должен увидеть работающие Claude и Claude Code.
    const EXE: &str = "airoute-test-claude.exe";

    /// Копия ping.exe под именем программы: просто живёт, пока её не закроют.
    fn run_copy(dir: &Path, name: &str) -> Child {
        std::fs::create_dir_all(dir).unwrap();
        let exe = dir.join(name);
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
        Command::new(exe).args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn start_times_of_own_processes_are_known() {
        const TIMED: &str = "airoute-test-start.exe";
        let d = tempfile::tempdir().unwrap();
        let mut first = run_copy(d.path(), TIMED);
        std::thread::sleep(Duration::from_millis(50));
        let mut second = run_copy(&d.path().join("b"), TIMED);
        let mut starts = process_starts(|name| name.eq_ignore_ascii_case(TIMED));
        for child in [&mut first, &mut second] {
            let _ = child.kill();
            let _ = child.wait();
        }
        starts.sort();
        assert!(starts.len() == 2 && starts[0] < starts[1], "{starts:?}");
    }

    #[test]
    fn another_users_copy_is_left_alone() {
        const OTHER: &str = "airoute-test-session.exe";
        let d = tempfile::tempdir().unwrap();
        let app = KnownApp { exes: &[OTHER], ..*APPS.iter().find(|a| a.id == "antigravity").unwrap() };
        let mut child = run_copy(d.path(), OTHER);
        let here = Snapshot::take().of(&app);
        // как будто процесс идёт в чужом сеансе
        let there = Snapshot(Snapshot::take().0, |pid| Some(u32::from(pid != std::process::id()))).of(&app);
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!((here, there), (vec![child.id()], vec![]));
    }

    /// Не тест сам по себе: вторая копия тестовой программы с окном за краем экрана.
    #[test]
    #[ignore = "запускается другим тестом отдельным процессом"]
    fn dummy_window() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        let Ok(mode) = std::env::var("AIROUTE_DUMMY_WINDOW") else { return };
        let (ex, style) = (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, WS_POPUP | WS_VISIBLE);
        // SAFETY: окно и сообщения принадлежат этому потоку
        unsafe {
            let window = CreateWindowExW(ex, w!("STATIC"), w!("airoute-test"), style, -32000, -32000, 10, 10, None, None, None, None).unwrap();
            println!("окно готово");
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                if message.message == WM_CLOSE && mode == "ignore" {
                    continue;
                }
                DispatchMessageW(&message);
                if !IsWindow(Some(window)).as_bool() {
                    std::process::exit(42);
                }
            }
        }
    }

    fn window_process(mode: &str) -> Child {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "platform::win::process::tests::dummy_window", "--ignored", "--nocapture"])
            .env("AIROUTE_DUMMY_WINDOW", mode)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap()));
        assert!(lines.map_while(Result::ok).any(|line| line.contains("окно готово")));
        child
    }

    /// Было: «Перезапустить» обрывало программу сразу, не дав ей сохраниться.
    #[test]
    fn a_window_is_asked_to_close_before_the_process_is_ended() {
        let (mut polite, mut stubborn) = (window_process("close"), window_process("ignore"));
        let started = Instant::now();
        close(&[polite.id()], Duration::from_secs(20));
        let quick = started.elapsed() < Duration::from_secs(10);
        let started = Instant::now();
        close(&[stubborn.id()], Duration::from_millis(500));
        let waited = started.elapsed() >= Duration::from_millis(500);
        assert_eq!((polite.wait().unwrap().code(), quick), (Some(42), true), "закрылась сама и ждать не пришлось");
        assert_eq!((stubborn.wait().unwrap().code(), waited), (Some(0), true), "не послушалась: завершена после ожидания");
    }

    /// Было: «Перезапустить» у Claude закрывало и Claude Code, у них один и тот же claude.exe.
    #[test]
    fn command_line_namesake_is_not_the_desktop_program() {
        let d = tempfile::tempdir().unwrap();
        let app = KnownApp { exes: &[EXE], ..APPS[0] };
        let mut cli = run_copy(&d.path().join("cli"), EXE);
        let only_cli = (Snapshot::take().of(&app), Snapshot::take().runs(&app));
        std::fs::create_dir_all(d.path().join("app/resources")).unwrap();
        std::fs::write(d.path().join("app/resources/app.asar"), b"").unwrap();
        let mut desktop = run_copy(&d.path().join("app"), EXE);
        let both = Snapshot::take().of(&app);
        kill(&both);
        let cli_alive = cli.try_wait().unwrap().is_none();
        for child in [&mut cli, &mut desktop] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!(only_cli, (vec![], false), "открыт только Claude Code: программа не запущена");
        assert_eq!(both, [desktop.id()]);
        assert!(cli_alive, "Claude Code закрыт вместе с программой");
    }

    /// Было: «Перезапустить» у ChatGPT закрывало и Codex CLI, он называется так же, как старая программа Codex.
    #[test]
    fn codex_cli_is_not_chatgpt() {
        const CHATGPT: &str = "airoute-test-chatgpt.exe";
        const CODEX: &str = "airoute-test-codex.exe";
        let d = tempfile::tempdir().unwrap();
        let app = KnownApp { exes: &[CHATGPT, CODEX], ..*APPS.iter().find(|a| a.id == "chatgpt").unwrap() };
        let mut cli = run_copy(&d.path().join("cli"), CODEX);
        let only_cli = Snapshot::take().runs(&app);
        std::fs::create_dir_all(d.path().join("app/resources")).unwrap();
        std::fs::write(d.path().join("app/resources/app.asar"), b"").unwrap();
        let mut chatgpt = run_copy(&d.path().join("app"), CHATGPT);
        let mut old_codex = run_copy(&d.path().join("app"), CODEX);
        let found = Snapshot::take().of(&app);
        kill(&found);
        let cli_alive = cli.try_wait().unwrap().is_none();
        for child in [&mut cli, &mut chatgpt, &mut old_codex] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert!(!only_cli, "открыт только Codex CLI: ChatGPT не запущен");
        assert_eq!(found, [chatgpt.id(), old_codex.id()], "ChatGPT и старая программа Codex находятся");
        assert!(cli_alive, "Codex CLI закрыт вместе с ChatGPT");
    }
}
