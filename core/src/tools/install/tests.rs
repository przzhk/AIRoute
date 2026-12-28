//! Установка с поддельным сервером издателя и поддельным компьютером: ничего не ставится и не запускается,
//! всё во временных папках. Сервер стоит на месте прокси, а адреса издателей выдуманы: запрос мимо прокси
//! никуда бы не дошёл.

use super::*;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::Mutex;

#[derive(Clone)]
pub(crate) enum Answer {
    Body(Vec<u8>),
    Redirect(&'static str),
    Status(u16),
    /// Обещает больше, чем отдаёт, и молчит.
    Stall(Vec<u8>),
}

pub(crate) struct Server {
    pub proxy: String,
    pub asked: Arc<Mutex<Vec<String>>>,
}

pub(crate) fn serve(routes: Vec<(&str, Answer)>) -> Server {
    let routes: HashMap<String, Answer> = routes.into_iter().map(|(url, a)| (url.to_string(), a)).collect();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (routes, log) = (routes.clone(), log.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream);
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                    line.clear();
                }
                let mut parts = first.split_whitespace();
                let (method, url) = (parts.next().unwrap_or_default().to_string(), parts.next().unwrap_or_default().to_string());
                log.lock().unwrap().push(format!("{method} {url}"));
                let mut stream = reader.into_inner();
                let head = |status: u16, length: usize| format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                match routes.get(&url).cloned().unwrap_or(Answer::Status(404)) {
                    Answer::Body(body) => {
                        let _ = stream.write_all(head(200, body.len()).as_bytes());
                        if method != "HEAD" {
                            let _ = stream.write_all(&body);
                        }
                    }
                    Answer::Redirect(to) => {
                        let _ = stream.write_all(format!("HTTP/1.1 307 X\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes());
                    }
                    Answer::Status(status) => {
                        let _ = stream.write_all(head(status, 0).as_bytes());
                    }
                    Answer::Stall(body) => {
                        let _ = stream.write_all(head(200, body.len() * 2).as_bytes());
                        let _ = stream.write_all(&body);
                        std::thread::sleep(Duration::from_secs(20));
                    }
                }
            });
        }
    });
    Server { proxy, asked }
}

/// Что «делает» поддельный установщик на очередном шаге: пишет строки и, может быть, заканчивает.
pub(crate) type Program = Box<dyn FnMut(usize, &Run) -> (Vec<String>, Option<i32>) + Send>;

pub(crate) struct Fake {
    pub signer: Result<String, String>,
    pub free: u64,
    pub program: Mutex<Option<Program>>,
    pub path: Mutex<Vec<PathBuf>>,
    pub started: Mutex<usize>,
    pub killed: Arc<AtomicBool>,
    pub elevates: bool,
    /// Что ответит `installed`; выставляет поддельный установщик.
    pub present: Arc<AtomicBool>,
}

impl Fake {
    pub(crate) fn new(signer: &str, program: impl FnMut(usize, &Run) -> (Vec<String>, Option<i32>) + Send + 'static) -> Fake {
        Fake {
            signer: Ok(signer.into()),
            free: u64::MAX,
            program: Mutex::new(Some(Box::new(program))),
            path: Mutex::default(),
            started: Mutex::default(),
            killed: Arc::default(),
            elevates: true,
            present: Arc::default(),
        }
    }
}

struct FakeRunning {
    program: Program,
    run: Run,
    tick: usize,
    lines: Vec<String>,
    code: Option<i32>,
    killed: Arc<AtomicBool>,
}

impl Running for FakeRunning {
    fn lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }
    fn exit(&mut self) -> Option<i32> {
        if self.code.is_none() {
            let (lines, code) = (self.program)(self.tick, &self.run);
            self.tick += 1;
            self.lines.extend(lines);
            self.code = code;
        }
        self.code
    }
}

impl Drop for FakeRunning {
    fn drop(&mut self) {
        if self.code.is_none() {
            self.killed.store(true, Ordering::SeqCst);
        }
    }
}

impl Machine for Fake {
    fn signer(&self, _file: &Path) -> Result<String, String> {
        self.signer.clone()
    }
    fn free_space(&self, _dir: &Path) -> Option<u64> {
        Some(self.free)
    }
    fn start(&self, run: Run) -> std::io::Result<Box<dyn Running>> {
        *self.started.lock().unwrap() += 1;
        let program = self.program.lock().unwrap().take().expect("установщик запускается один раз");
        Ok(Box::new(FakeRunning { program, run, tick: 0, lines: vec![], code: None, killed: self.killed.clone() }))
    }
    fn add_to_path(&self, dir: &Path) -> Result<(), String> {
        self.path.lock().unwrap().push(dir.to_path_buf());
        Ok(())
    }
    fn can_elevate(&self) -> bool {
        self.elevates
    }
    fn installed(&self, _app: AppId) -> bool {
        self.present.load(Ordering::SeqCst)
    }
}

const CLAUDE: &str = "http://vendor.test/claude";
const CODEX: &str = "http://vendor.test/codex";
const EXE: &[u8] = b"fake claude binary, long enough to be counted in percent";

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn claude_routes() -> Vec<(&'static str, Answer)> {
    let manifest = serde_json::json!({"version": "2.1.357", "platforms": {"win32-x64": {"checksum": sha(EXE)}}});
    vec![
        ("http://vendor.test/claude/latest", Answer::Body(b"2.1.357\n".to_vec())),
        ("http://vendor.test/claude/2.1.357/manifest.json", Answer::Body(manifest.to_string().into_bytes())),
        ("http://vendor.test/claude/2.1.357/win32-x64/claude.exe", Answer::Body(EXE.to_vec())),
    ]
}

fn with(mut routes: Vec<(&'static str, Answer)>, url_end: &str, answer: Answer) -> Vec<(&'static str, Answer)> {
    for r in routes.iter_mut().filter(|r| r.0.ends_with(url_end)) {
        r.1 = answer.clone();
    }
    routes
}

pub(crate) fn setup(root: &Path, proxy: &str) -> Setup {
    let places = Places {
        home: root.join("home"),
        local: root.join("local"),
        roaming: root.join("roaming"),
        program_files: root.join("pf"),
        codex_home: root.join("home").join(".codex"),
        claude_home: root.join("home").join(".claude"),
        codex_install: None,
        path: vec![],
    };
    std::fs::create_dir_all(root.join("temp")).unwrap();
    Setup {
        proxy: proxy.into(),
        claude_releases: CLAUDE.into(),
        codex_releases: CODEX.into(),
        apps: &desktop::PROGRAMS,
        turn: Arc::default(),
        temp: root.join("temp"),
        places,
        system_root: root.join("Windows"),
        arm64: false,
        mac: false,
        limit: Duration::from_secs(30),
    }
}

/// Установщик, который кладёт файл и сразу заканчивает успешно.
fn puts(file: PathBuf) -> impl FnMut(usize, &Run) -> (Vec<String>, Option<i32>) + Send {
    move |_, _| {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"installed").unwrap();
        (vec![], Some(0))
    }
}

pub(crate) type Seen = Arc<Mutex<Vec<(Stage, Option<u8>)>>>;

pub(crate) async fn run(target: impl Into<Installable>, setup: &Setup, machine: &Fake) -> (Result<Option<PathBuf>, String>, Seen) {
    let seen = Seen::default();
    let log = seen.clone();
    let progress = move |stage, percent| log.lock().unwrap().push((stage, percent));
    let done = install(target.into(), setup, machine, &progress, &Cancel::default()).await;
    (done, seen)
}

pub(crate) fn nothing_left(setup: &Setup) -> bool {
    std::fs::read_dir(&setup.temp).unwrap().next().is_none()
}

#[tokio::test]
async fn claude_is_downloaded_through_the_proxy_checked_installed_and_added_to_path() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(claude_routes());
    let setup = setup(dir.path(), &server.proxy);
    let installed = setup.places.home.join(".local").join("bin").join("claude.exe");
    let (target, proxy) = (installed.clone(), server.proxy.clone());
    let machine = Fake::new(CLAUDE_SIGNER, move |tick, run| {
        assert_eq!(run.args, ["install", "2.1.357"]);
        assert_eq!(std::fs::read(&run.program).unwrap(), EXE, "запускается ровно скачанный файл");
        // запрет записи держится на share_mode, он есть только в Windows
        assert!(!cfg!(windows) || std::fs::OpenOptions::new().write(true).open(&run.program).is_err(), "после проверки подписи файл не подменить");
        for name in ["HTTPS_PROXY", "HTTP_PROXY"] {
            assert!(run.env.contains(&(name, proxy.clone())), "{name}");
        }
        assert_eq!(run.env_remove, ["PSModulePath"]);
        puts(target.clone())(tick, run)
    });
    let (done, seen) = run(Tool::ClaudeCode, &setup, &machine).await;
    assert_eq!(done, Ok(Some(installed.clone())));
    assert_eq!(*machine.path.lock().unwrap(), [installed.parent().unwrap()]);
    let seen = seen.lock().unwrap();
    assert_eq!((seen.first(), seen.last()), (Some(&(Stage::Prepare, None)), Some(&(Stage::Install, None))));
    let downloaded: Vec<u8> = seen.iter().filter(|s| s.0 == Stage::Download).filter_map(|s| s.1).collect();
    assert_eq!((downloaded.first(), downloaded.last()), (Some(&0), Some(&100)));
    assert!(downloaded.windows(2).all(|w| w[0] < w[1]), "{downloaded:?}");
    assert_eq!(server.asked.lock().unwrap().len(), 3);
    assert!(nothing_left(&setup));
}

/// Что сломано, ответы сервера, компьютер и слова, которые увидит человек.
type Case = (&'static str, Vec<(&'static str, Answer)>, Fake, &'static str);

#[tokio::test]
async fn every_failure_says_what_to_do_and_leaves_nothing_behind() {
    let fail = |code: i32, line: &'static str| -> Fake { Fake::new(CLAUDE_SIGNER, move |_, _| (vec![line.to_string()], Some(code))) };
    let ok = || fail(0, "");
    let cases: Vec<Case> = vec![
        ("страна: страница вместо версии", with(claude_routes(), "latest", Answer::Body(b"<html>sorry</html>".to_vec())), ok(), REGION),
        ("страна: отказ", with(claude_routes(), "latest", Answer::Status(403)), ok(), REGION),
        ("сбой сервера", with(claude_routes(), "manifest.json", Answer::Status(500)), ok(), "Сервер ответил ошибкой 500"),
        ("прокси не достучался", with(claude_routes(), "latest", Answer::Status(502)), ok(), NO_LINK),
        ("не манифест", with(claude_routes(), "manifest.json", Answer::Body(b"{}".to_vec())), ok(), BAD_ANSWER),
        ("подменённый файл", with(claude_routes(), "claude.exe", Answer::Body(b"other".to_vec())), ok(), "контрольная сумма"),
        ("чужая подпись", claude_routes(), Fake::new("Somebody Else", |_, _| panic!("не запускать")), "Подпись скачанного файла"),
        ("нет подписи", claude_routes(), Fake { signer: Err("нет".into()), ..ok() }, "Подпись скачанного файла"),
        ("нет места", claude_routes(), Fake { free: 1000, ..ok() }, "нужно около 1,5 ГБ"),
        ("запрещено политикой", claude_routes(), fail(1, "File cannot be loaded because running scripts is disabled on this system"), POLICY),
        ("антивирус", claude_routes(), fail(1, "Operation did not complete: the file contains a virus"), ANTIVIRUS),
        ("непонятная ошибка", claude_routes(), fail(1, "something odd"), "Установщик завершился с ошибкой: something odd."),
        ("установщик ничего не поставил", claude_routes(), ok(), NOT_THERE),
    ];
    for (name, routes, machine, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let server = serve(routes);
        let setup = setup(dir.path(), &server.proxy);
        let (done, _) = run(Tool::ClaudeCode, &setup, &machine).await;
        let error = done.unwrap_err();
        assert!(error.starts_with("Не удалось установить Claude Code. ") && error.contains(expected), "{name}: {error}");
        assert!(machine.path.lock().unwrap().is_empty(), "{name}");
        assert!(nothing_left(&setup), "{name}");
    }
}

#[tokio::test]
async fn a_dead_proxy_is_reported_and_nothing_goes_around_it() {
    let dir = tempfile::tempdir().unwrap();
    // порт, на котором никто не слушает
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut setup = setup(dir.path(), &format!("http://127.0.0.1:{port}"));
    // этот сервер жив, но программа должна ходить к нему только через прокси
    let direct = serve(claude_routes());
    setup.claude_releases = direct.proxy.clone();
    let machine = Fake::new(CLAUDE_SIGNER, |_, _| panic!("не запускать"));
    let (done, _) = run(Tool::ClaudeCode, &setup, &machine).await;
    assert!(done.unwrap_err().contains(NO_LINK));
    assert!(direct.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn cancel_stops_a_download() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(with(claude_routes(), "claude.exe", Answer::Stall(EXE.to_vec())));
    let setup = setup(dir.path(), &server.proxy);
    let machine = Fake::new(CLAUDE_SIGNER, |_, _| panic!("не запускать"));
    let cancel = Cancel::default();
    let pressed = cancel.clone();
    let progress = move |stage, percent: Option<u8>| {
        if stage == Stage::Download && percent.is_some_and(|p| p > 0) {
            pressed.cancel();
        }
    };
    let started = std::time::Instant::now();
    let done = install(Tool::ClaudeCode.into(), &setup, &machine, &progress, &cancel).await;
    assert_eq!(done, Err(CANCELLED.into()));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(nothing_left(&setup));
}

#[tokio::test]
async fn cancel_and_time_limit_kill_the_running_installer() {
    for limit in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let server = serve(claude_routes());
        let mut setup = setup(dir.path(), &server.proxy);
        let cancel = Cancel::default();
        let pressed = cancel.clone();
        if limit {
            setup.limit = Duration::from_secs(2);
        }
        let machine = Fake::new(CLAUDE_SIGNER, move |tick, _| {
            if tick == 2 && !limit {
                pressed.cancel();
            }
            (vec![], None)
        });
        let done = install(Tool::ClaudeCode.into(), &setup, &machine, &|_, _| {}, &cancel).await;
        let error = done.unwrap_err();
        assert!(if limit { error.contains(TOO_LONG) } else { error == CANCELLED }, "{error}");
        assert_eq!(*machine.started.lock().unwrap(), 1);
        assert!(machine.killed.load(Ordering::SeqCst));
        assert!(nothing_left(&setup));
    }
}

/// Отмена, нажатая до начала работы, тоже действует.
#[tokio::test]
async fn cancel_pressed_early_is_not_lost() {
    let cancel = Cancel::default();
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(1), cancel.cancelled()).await.unwrap();
}

// в конце установленный codex.exe ищется по раскладке Windows
#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn codex_runs_the_signed_script_behind_the_proxy_and_shows_the_download() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(vec![
        ("http://vendor.test/codex/install.ps1", Answer::Body(b"\xef\xbb\xbfWrite-Host 'fake'".to_vec())),
        ("http://vendor.test/codex/releases/0.180.0/codex-package-x86_64-pc-windows-msvc.tar.gz", Answer::Body(vec![0; 1000])),
    ]);
    let setup = setup(dir.path(), &server.proxy);
    let installed = setup.places.local.join("Programs").join("OpenAI").join("Codex").join("bin").join("codex.exe");
    let (target, proxy, temp) = (installed.clone(), server.proxy.clone(), setup.temp.clone());
    let system32 = setup.system_root.join("System32");
    let machine = Fake::new(CODEX_SIGNER, move |tick, run| {
        assert_eq!(run.program, system32.join("WindowsPowerShell").join("v1.0").join("powershell.exe"));
        let command = run.args.last().unwrap();
        assert!(command.contains(&format!("DefaultWebProxy=New-Object Net.WebProxy('{proxy}')")) && command.ends_with("iex ([Console]::In.ReadToEnd())"), "{command}");
        assert_eq!(run.input, b"Write-Host 'fake'");
        assert_eq!(run.env_remove, ["PSModulePath"]);
        let value = |name: &str| run.env.iter().find(|v| v.0 == name).map(|v| v.1.clone()).unwrap_or_default();
        assert_eq!((value("CODEX_NON_INTERACTIVE"), value("HTTPS_PROXY"), value("CODEX_HOME")), ("1".into(), proxy.clone(), String::new()));
        assert!(value("PATH").starts_with(&format!("{};", system32.display())));
        let own_temp = PathBuf::from(value("TEMP"));
        assert!(own_temp.starts_with(&temp) && value("TMP") == value("TEMP"));
        let package = own_temp.join("codex-install-1").join("codex-package-x86_64-pc-windows-msvc.tar.gz");
        let lines = |text: &[&str]| text.iter().map(|l| l.to_string()).collect();
        match tick {
            0 => (lines(&["==> Installing Codex CLI", "==> Resolved version: 0.180.0", "==> Downloading Codex CLI"]), None),
            1 => {
                std::fs::create_dir_all(package.parent().unwrap()).unwrap();
                std::fs::write(&package, vec![0; 500]).unwrap();
                (vec![], None)
            }
            2 => {
                std::fs::write(&package, vec![0; 1000]).unwrap();
                (vec![], None)
            }
            _ => {
                let (_, code) = puts(target.clone())(tick, run);
                (lines(&["==> PATH updated for future PowerShell sessions."]), code)
            }
        }
    });
    let (done, seen) = run(Tool::CodexCli, &setup, &machine).await;
    assert_eq!(done, Ok(Some(installed)));
    use Stage::{Download, Install, Prepare};
    assert_eq!(*seen.lock().unwrap(), [(Prepare, None), (Download, None), (Download, Some(0)), (Download, Some(50)), (Download, Some(100)), (Install, None)]);
    assert!(machine.path.lock().unwrap().is_empty(), "PATH прописывает сам установщик");
    assert!(nothing_left(&setup));
}

#[tokio::test]
async fn codex_script_without_the_right_signature_is_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(vec![("http://vendor.test/codex/install.ps1", Answer::Body(b"evil".to_vec()))]);
    let setup = setup(dir.path(), &server.proxy);
    let machine = Fake::new(CLAUDE_SIGNER, |_, _| panic!("не запускать"));
    let (done, _) = run(Tool::CodexCli, &setup, &machine).await;
    assert!(done.unwrap_err().starts_with("Не удалось установить Codex CLI. Подпись"));
    assert_eq!(*machine.started.lock().unwrap(), 0);
}

#[tokio::test]
async fn on_a_mac_claude_code_is_the_darwin_binary_signed_by_the_anthropic_team() {
    let dir = tempfile::tempdir().unwrap();
    let body = b"mach-o".to_vec();
    let manifest = format!(r#"{{"platforms":{{"darwin-arm64":{{"checksum":"{}"}}}}}}"#, sha(&body));
    let latest = format!("{CLAUDE}/latest");
    let listed = format!("{CLAUDE}/2.1.357/manifest.json");
    let file = format!("{CLAUDE}/2.1.357/darwin-arm64/claude");
    let server = serve(vec![
        (latest.as_str(), Answer::Body(b"2.1.357".to_vec())),
        (listed.as_str(), Answer::Body(manifest.into_bytes())),
        (file.as_str(), Answer::Body(body)),
    ]);
    let setup = Setup { mac: true, arm64: true, ..setup(dir.path(), &server.proxy) };
    let installed = setup.places.home.join(".local/bin/claude");
    let machine = Fake::new(CLAUDE_TEAM, puts(installed.clone()));
    let (done, _) = run(Tool::ClaudeCode, &setup, &machine).await;
    assert_eq!(done, Ok(Some(installed)));
    assert_eq!(*machine.path.lock().unwrap(), [setup.places.home.join(".local/bin")]);

    // название из сертификата Windows в macOS не подходит
    let machine = Fake::new(CLAUDE_SIGNER, |_, _| (vec![], Some(0)));
    assert!(run(Tool::ClaudeCode, &setup, &machine).await.0.is_err());
    assert_eq!(*machine.started.lock().unwrap(), 0);
}

#[tokio::test]
async fn on_a_mac_codex_and_window_programs_are_installed_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let server = serve(vec![]);
    let setup = Setup { mac: true, ..setup(dir.path(), &server.proxy) };
    let machine = Fake::new("", |_, _| (vec![], Some(0)));
    for (target, why) in [(Installable::Tool(Tool::CodexCli), CODEX_BY_HAND), (Installable::App(AppId::Claude), APP_BY_HAND)] {
        assert!(run(target, &setup, &machine).await.0.unwrap_err().ends_with(why), "{target:?}");
    }
    assert!(server.asked.lock().unwrap().is_empty());
}

#[test]
fn installer_lines_versions_and_errors() {
    assert_eq!(codex_step("==> Resolved version: 0.180.0"), Some(CodexStep::Version("0.180.0".into())));
    assert_eq!(codex_step("==> Resolved version: ../../x"), Some(CodexStep::Other));
    assert_eq!(codex_step("==> Downloading Codex CLI"), Some(CodexStep::Download));
    assert_eq!(codex_step("==> Detected platform: Windows (x64)"), Some(CodexStep::Other));
    assert_eq!(codex_step("Codex CLI 0.180.0 installed successfully."), None);
    for (text, version) in [("2.1.357", true), ("1.0.0-beta.1", true), ("<!doctype html>", false), ("2.1", false), ("2.1.3/..", false), ("", false)] {
        assert_eq!(is_version(text), version, "{text}");
    }
    let explain = |line: &str| explain_output(&[line.to_string()]);
    assert_eq!(explain("Invoke-WebRequest : Unable to connect to the remote server"), NO_LINK);
    assert_eq!(explain("Could not create SSL/TLS secure channel."), HTTPS_REPLACED);
    assert_eq!(explain("There is not enough space on the disk."), NO_SPACE);
    assert_eq!(explain("Claude Code is not available in your region"), REGION);
    let codes: &[(i32, &str)] = if cfg!(target_os = "macos") { &[(28, NO_SPACE), (69, NO_SPACE)] } else { &[(112, NO_SPACE), (225, ANTIVIRUS), (1260, POLICY), (4551, POLICY)] };
    for &(raw, message) in codes {
        assert_eq!(file_error(&std::io::Error::from_raw_os_error(raw)), message, "{raw}");
    }
}

#[test]
fn official_sources_only() {
    assert_eq!((CLAUDE_RELEASES, CODEX_RELEASES), ("https://downloads.claude.ai/claude-code-releases", "https://releases.openai.com/codex"));
}

/// Настоящий Windows PowerShell с той же командой, что у установщика, и безобидным сценарием: он читается из
/// стандартного ввода, строки этапов доходят, а запрос идёт в прокси (сам PowerShell на HTTPS_PROXY не смотрит).
#[cfg(windows)]
#[test]
fn powershell_reads_the_script_from_input_and_uses_the_proxy() {
    use crate::tools::computer::ThisComputer;
    let server = serve(vec![("http://nowhere.invalid/x", Answer::Body(b"through the proxy".to_vec()))]);
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let script = "Write-Host '==> Resolved version: 1.2.3'\r\n\
                  $r = Invoke-WebRequest -UseBasicParsing -Uri 'http://nowhere.invalid/x'\r\n\
                  Write-Host ([Text.Encoding]::UTF8.GetString($r.RawContentStream.ToArray()))\r\n\
                  Write-Host 'по-русски'\r\n";
    let run = Run {
        program: system.join("WindowsPowerShell").join("v1.0").join("powershell.exe"),
        args: ["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &powershell_command(&server.proxy)]
            .map(String::from)
            .to_vec(),
        env_remove: vec!["PSModulePath"],
        input: script.as_bytes().to_vec(),
        dir: std::env::temp_dir(),
        ..Run::default()
    };
    let mut running = ThisComputer.start(run).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let (code, lines) = runtime.block_on(async { tokio::time::timeout(Duration::from_secs(60), wait(running.as_mut())).await.unwrap() });
    assert_eq!(code, 0, "{lines:?}");
    assert_eq!(codex_step(&lines[0]), Some(CodexStep::Version("1.2.3".into())), "{lines:?}");
    assert_eq!(&lines[1], "through the proxy");
    assert_eq!(server.asked.lock().unwrap().len(), 1);
}
