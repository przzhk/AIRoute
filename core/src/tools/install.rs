//! Установка по кнопке. Всё скачивается только через прокси человека и проверяется по подписи издателя; здесь
//! программы для терминала (им не нужны ни права администратора, ни Node.js) и общее с tools/desktop.rs.
//!
//! - Claude Code: берём exe с downloads.claude.ai, сверяем SHA-256 из манифеста и подпись «Anthropic, PBC»,
//!   затем запускаем его `install`. PATH установщик не меняет, поэтому это делаем мы.
//! - Codex CLI: запускаем официальный install.ps1 с releases.openai.com, проверив подпись «OpenAI OpCo, LLC».
//!   Раскладку и PATH делает он сам.
//! - macOS: кнопкой ставится только Claude Code (двоичный файл, подпись по номеру команды разработчика). Codex CLI
//!   и программы с окнами человек ставит сам: у их установщиков нет подписи, которую здесь можно проверить.
//!
//! Система (подпись, запуск, место на диске, PATH) спрятана за `Machine`: всё остальное проверяется
//! с поддельным сервером и временными папками.

use super::{desktop, find, Places, Tool};
use crate::config::{relay_url, NO_PROXY_LIST};
use airoute_contract::AppId;
pub use airoute_contract::{Installable, Stage};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

/// Отменённая установка отвечает ровно этим.
pub const CANCELLED: &str = "Установка отменена";

const CLAUDE_RELEASES: &str = "https://downloads.claude.ai/claude-code-releases";
const CODEX_RELEASES: &str = "https://releases.openai.com/codex";
const CLAUDE_SIGNER: &str = "Anthropic, PBC";
const CODEX_SIGNER: &str = "OpenAI OpCo, LLC";
/// Номер команды разработчика Anthropic: в macOS сравниваются номера, а не названия.
const CLAUDE_TEAM: &str = "Q6L2SF6YDW";
const CODEX_BY_HAND: &str = "В macOS AIRoute пока не ставит Codex CLI сам. Установите его по инструкции OpenAI (developers.openai.com/codex/cli) — AIRoute найдёт и подключит его.";
const APP_BY_HAND: &str = "В macOS программы с окнами ставятся со страницы загрузки издателя.";
/// Свободное место: у Claude Code файл в 330 МБ скачивается и ставится копией, у Codex архив в 210 МБ распаковывается.
const NEEDED_SPACE: u64 = 1_500_000_000;
/// Дольше программа для терминала не ставится: установщик Codex, например, может бесконечно ждать чужую блокировку.
const TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Столько сервер может молчать посреди загрузки.
const STALL: Duration = Duration::from_secs(60);
/// Установщики идут по одному: вместе они мешают друг другу, а вопросы Windows наслаиваются.
static TURN: LazyLock<Arc<tokio::sync::Mutex<()>>> = LazyLock::new(Default::default);

/// Кнопка «Отмена».
#[derive(Clone, Default)]
pub struct Cancel(Arc<(AtomicBool, tokio::sync::Notify)>);

impl Cancel {
    pub fn cancel(&self) {
        self.0 .0.store(true, Ordering::SeqCst);
        self.0 .1.notify_waiters();
    }

    async fn cancelled(&self) {
        let notified = self.0 .1.notified();
        tokio::pin!(notified);
        // подписка до проверки флага: отмена между ними не потеряется
        notified.as_mut().enable();
        if !self.0 .0.load(Ordering::SeqCst) {
            notified.await;
        }
    }
}

/// Откуда ставить, через что и куда.
pub struct Setup {
    /// Прокси для всех обращений: релей AIRoute.
    pub proxy: String,
    pub claude_releases: String,
    pub codex_releases: String,
    pub apps: &'static [desktop::Program],
    pub turn: Arc<tokio::sync::Mutex<()>>,
    /// Где держать скачанное, пока идёт установка.
    pub temp: PathBuf,
    pub places: Places,
    pub system_root: PathBuf,
    pub arm64: bool,
    /// Ставим на macOS.
    pub mac: bool,
    pub limit: Duration,
}

impl Setup {
    pub fn official(relay_port: u16) -> Setup {
        // процессор компьютера, а не этой сборки: x64-программа под Windows на ARM видит его здесь
        let arch = std::env::var("PROCESSOR_ARCHITEW6432").or_else(|_| std::env::var("PROCESSOR_ARCHITECTURE")).unwrap_or_default();
        Setup {
            proxy: relay_url(relay_port),
            claude_releases: CLAUDE_RELEASES.into(),
            codex_releases: CODEX_RELEASES.into(),
            apps: &desktop::PROGRAMS,
            turn: TURN.clone(),
            temp: std::env::temp_dir(),
            places: Places::system(),
            system_root: std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()),
            arm64: arch.eq_ignore_ascii_case("ARM64") || cfg!(all(target_os = "macos", target_arch = "aarch64")),
            mac: cfg!(target_os = "macos"),
            limit: TIME_LIMIT,
        }
    }
}

/// Программа, которую нужно запустить.
#[derive(Debug, Default)]
pub struct Run {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(&'static str, String)>,
    pub env_remove: Vec<&'static str>,
    pub input: Vec<u8>,
    pub dir: PathBuf,
    /// С правами администратора: Windows спросит разрешение; окружение, ввод и вывод тогда не передаются.
    pub elevated: bool,
}

/// Запущенный установщик. Если его бросить незаконченным, он завершается вместе с дочерними процессами (кроме
/// запущенного с правами администратора: его из обычной программы не остановить).
pub trait Running: Send {
    /// Строки вывода, появившиеся с прошлого вызова.
    fn lines(&mut self) -> Vec<String>;
    /// Код выхода, когда программа закончила.
    fn exit(&mut self) -> Option<i32>;
}

pub trait Machine: Send + Sync {
    /// Кем подписан файл; ошибка — подписи нет или она не прошла проверку.
    fn signer(&self, file: &Path) -> Result<String, String>;
    fn free_space(&self, dir: &Path) -> Option<u64>;
    fn start(&self, run: Run) -> std::io::Result<Box<dyn Running>>;
    /// Добавляет папку в PATH пользователя, чтобы программа находилась в новых окнах терминала.
    fn add_to_path(&self, dir: &Path) -> Result<(), String>;
    /// Даст ли Windows права администратора этому же пользователю.
    fn can_elevate(&self) -> bool;
    /// Есть ли программа с окном на компьютере.
    fn installed(&self, app: AppId) -> bool;
}

pub type Progress<'a> = &'a (dyn Fn(Stage, Option<u8>) + Send + Sync);

/// Временная папка одной установки: убирается при любом исходе.
pub(super) struct Work(pub(super) PathBuf);

impl Work {
    pub(super) fn new(temp: &Path) -> Result<Work, String> {
        let dir = temp.join(format!("AIRoute-install-{}", crate::config::new_id()));
        std::fs::create_dir_all(&dir).map_err(|e| file_error(&e))?;
        Ok(Work(dir))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // только что завершённые процессы ещё секунду держат свои файлы
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Ставит программу; для программы для терминала возвращает путь к ней. Ошибка — фразой для человека: что случилось
/// и что сделать.
pub async fn install(target: Installable, setup: &Setup, machine: &dyn Machine, progress: Progress<'_>, cancel: &Cancel) -> Result<Option<PathBuf>, String> {
    let done = match target {
        Installable::Tool(tool) => terminal(tool, setup, machine, progress, cancel).await.map(Some),
        Installable::App(_) if setup.mac => Err(APP_BY_HAND.into()),
        Installable::App(app) => match setup.apps.iter().find(|p| p.app == app) {
            Some(program) => desktop::install(program, setup, machine, progress, cancel).await.map(|()| None),
            None => Err(NOT_THERE.into()),
        },
    };
    done.map_err(|e| if e == CANCELLED { e } else { format!("Не удалось установить {}. {e}", super::name(target)) })
}

async fn terminal(tool: Tool, setup: &Setup, machine: &dyn Machine, progress: Progress<'_>, cancel: &Cancel) -> Result<PathBuf, String> {
    if setup.mac && tool == Tool::CodexCli {
        return Err(CODEX_BY_HAND.into());
    }
    let work = Work::new(&setup.temp)?;
    let flow = async {
        progress(Stage::Prepare, None);
        room(machine, &[&setup.temp, &setup.places.home], NEEDED_SPACE)?;
        let http = client(&setup.proxy)?;
        match tool {
            Tool::ClaudeCode => claude(setup, machine, &http, &work.0, progress).await,
            Tool::CodexCli => codex(setup, machine, &http, &work.0, progress).await,
        }
    };
    cancellable(setup.limit, cancel, flow).await
}

/// Работа с ограничением по времени, которую обрывает «Отмена».
pub(super) async fn cancellable<T>(limit: Duration, cancel: &Cancel, work: impl std::future::Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::select! {
        done = tokio::time::timeout(limit, work) => done.unwrap_or_else(|_| Err(TOO_LONG.into())),
        () = cancel.cancelled() => Err(CANCELLED.into()),
    }
}

/// Хватает ли места в этих папках.
pub(super) fn room(machine: &dyn Machine, folders: &[&Path], needed: u64) -> Result<(), String> {
    if folders.iter().any(|dir| machine.free_space(dir).is_some_and(|free| free < needed)) {
        let gigabytes = (needed as f64 / 1e9).to_string().replace('.', ",");
        return Err(format!("Не хватает места на диске: нужно около {gigabytes} ГБ свободного. Освободите место и попробуйте снова."));
    }
    Ok(())
}

/// Очередь на установщик.
pub(super) async fn turn<'a>(setup: &'a Setup, progress: Progress<'_>) -> tokio::sync::MutexGuard<'a, ()> {
    if let Ok(turn) = setup.turn.try_lock() {
        return turn;
    }
    progress(Stage::Wait, None);
    let turn = setup.turn.lock().await;
    progress(Stage::Prepare, None);
    turn
}

/// Держит скачанный файл открытым только на чтение: после проверки подписи его не подменить.
pub(super) fn hold(file: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // FILE_SHARE_READ: читать и запускать можно, писать, переименовывать и удалять — нет
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1);
    options.open(file)
}

// ---------- Claude Code ----------

async fn claude(setup: &Setup, machine: &dyn Machine, http: &reqwest::Client, work: &Path, progress: Progress<'_>) -> Result<PathBuf, String> {
    let base = &setup.claude_releases;
    let latest = get_bytes(http, &format!("{base}/latest")).await?;
    let version = String::from_utf8_lossy(&latest).trim().to_string();
    // вместо версии приходит страница, когда сервис закрыт для страны прокси
    if !is_version(&version) {
        return Err(REGION.into());
    }
    let manifest = get_bytes(http, &format!("{base}/{version}/manifest.json")).await?;
    let (platform, name, signer) = match (setup.mac, setup.arm64) {
        (false, false) => ("win32-x64", "claude.exe", CLAUDE_SIGNER),
        (false, true) => ("win32-arm64", "claude.exe", CLAUDE_SIGNER),
        (true, false) => ("darwin-x64", "claude", CLAUDE_TEAM),
        (true, true) => ("darwin-arm64", "claude", CLAUDE_TEAM),
    };
    let manifest: serde_json::Value = serde_json::from_slice(&manifest).map_err(|_| BAD_ANSWER.to_string())?;
    let checksum = manifest["platforms"][platform]["checksum"].as_str().filter(|c| c.len() == 64).ok_or(BAD_ANSWER)?;

    let exe = work.join(name);
    let sum = download(get(http, &format!("{base}/{version}/{platform}/{name}")).await?, &exe, progress).await?;
    if !sum.eq_ignore_ascii_case(checksum) {
        return Err("Скачанный файл повреждён: не совпала контрольная сумма. Попробуйте ещё раз.".into());
    }
    let _held = hold(&exe).map_err(|e| file_error(&e))?;
    signed_by(machine, &exe, signer)?;
    #[cfg(unix)]
    std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(|e| file_error(&e))?;

    let _turn = turn(setup, progress).await;
    progress(Stage::Install, None);
    let run = Run {
        program: exe,
        args: vec!["install".into(), version],
        env: proxy_env(&setup.proxy),
        env_remove: vec!["PSModulePath"],
        dir: work.to_path_buf(),
        ..Run::default()
    };
    let mut running = machine.start(run).map_err(|e| file_error(&e))?;
    let (code, output) = wait(running.as_mut()).await;
    finished(code, &output)?;
    let folder = setup.places.home.join(".local").join("bin");
    let installed = folder.join(name);
    if !installed.is_file() {
        return Err(NOT_THERE.into());
    }
    machine.add_to_path(&folder).map_err(|e| format!("Программа установлена, но не добавлена в PATH: {e}. Попробуйте установить ещё раз."))?;
    Ok(installed)
}

/// «2.1.357», возможно с хвостом вроде «-beta.1».
pub(super) fn is_version(text: &str) -> bool {
    let core = text.split(['-', '+']).next().unwrap_or_default();
    let numbers: Vec<&str> = core.split('.').collect();
    text.len() < 64
        && numbers.len() == 3
        && numbers.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-+.".contains(&b))
}

// ---------- Codex CLI ----------

/// Команда PowerShell перед установщиком. Windows PowerShell не смотрит на HTTPS_PROXY, поэтому прокси задаётся
/// здесь; сам установщик читается из стандартного ввода.
fn powershell_command(proxy: &str) -> String {
    format!(
        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; $ProgressPreference='SilentlyContinue'; \
         [Net.ServicePointManager]::SecurityProtocol=[Net.ServicePointManager]::SecurityProtocol -bor 3072; \
         [Net.WebRequest]::DefaultWebProxy=New-Object Net.WebProxy('{proxy}'); \
         iex ([Console]::In.ReadToEnd())"
    )
}

async fn codex(setup: &Setup, machine: &dyn Machine, http: &reqwest::Client, work: &Path, progress: Progress<'_>) -> Result<PathBuf, String> {
    let base = &setup.codex_releases;
    let script = get_bytes(http, &format!("{base}/install.ps1")).await?;
    let file = work.join("install.ps1");
    std::fs::write(&file, &script).map_err(|e| file_error(&e))?;
    signed_by(machine, &file, CODEX_SIGNER)?;

    // своя TEMP: видно, сколько архива скачано, и после отмены ничего не остаётся
    let temp = work.join("tmp");
    std::fs::create_dir_all(&temp).map_err(|e| file_error(&e))?;
    let system32 = setup.system_root.join("System32");
    let mut env = proxy_env(&setup.proxy);
    // System32 первой: чужой tar из PATH не понимает путь с буквой диска
    let path = std::env::var("PATH").unwrap_or_default();
    env.extend([
        ("CODEX_NON_INTERACTIVE", "1".to_string()),
        ("TEMP", temp.display().to_string()),
        ("TMP", temp.display().to_string()),
        ("PATH", format!("{};{path}", system32.display())),
    ]);
    if setup.places.codex_home != setup.places.home.join(".codex") {
        env.push(("CODEX_HOME", setup.places.codex_home.display().to_string()));
    }
    let script = script.strip_prefix(b"\xef\xbb\xbf").map(<[u8]>::to_vec).unwrap_or(script);
    let run = Run {
        program: powershell(&setup.system_root),
        args: ["-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &powershell_command(&setup.proxy)]
            .map(String::from)
            .to_vec(),
        env,
        // унаследованный от PowerShell 7 список модулей ломает Get-FileHash
        env_remove: vec!["PSModulePath"],
        input: script,
        dir: work.to_path_buf(),
        elevated: false,
    };
    // установщик Codex скачивает сам, поэтому очередь — на всё время его работы
    let _turn = turn(setup, progress).await;
    let mut running = machine.start(run).map_err(|e| file_error(&e))?;
    let target = if setup.arm64 { "aarch64" } else { "x86_64" };
    let (mut version, mut downloading, mut total, mut told) = (None::<String>, false, None, None);
    let mut output = Vec::new();
    let code = loop {
        // сначала код, потом строки: после выхода в них уже всё, что программа написала
        let code = running.exit();
        for line in running.lines() {
            match codex_step(&line) {
                Some(CodexStep::Version(v)) => version = Some(v),
                Some(CodexStep::Download) => {
                    downloading = true;
                    progress(Stage::Download, None);
                    if let Some(v) = &version {
                        total = size_of(http, &format!("{base}/releases/{v}/codex-package-{target}-pc-windows-msvc.tar.gz")).await;
                    }
                }
                Some(CodexStep::Other) if downloading => {
                    downloading = false;
                    progress(Stage::Install, None);
                }
                _ => {}
            }
            output.push(line);
        }
        if let Some(code) = code {
            break code;
        }
        if downloading {
            let percent = percent(archive_size(&temp), total);
            if percent.is_some() && told != percent {
                told = percent;
                progress(Stage::Download, percent);
                // архив целиком: дальше распаковка, о которой установщик ничего не пишет
                if percent == Some(100) {
                    downloading = false;
                    progress(Stage::Install, None);
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    finished(code, &output)?;
    find(Tool::CodexCli, &setup.places).ok_or_else(|| NOT_THERE.to_string())
}

#[derive(Debug, PartialEq)]
enum CodexStep {
    Version(String),
    Download,
    Other,
}

/// Установщик Codex пишет этапы строками «==> …».
fn codex_step(line: &str) -> Option<CodexStep> {
    let step = line.trim().strip_prefix("==> ")?;
    if let Some(version) = step.strip_prefix("Resolved version: ").map(str::trim) {
        // версия попадает в адрес запроса, поэтому всё непохожее на неё — просто очередной этап
        return Some(if is_version(version) { CodexStep::Version(version.into()) } else { CodexStep::Other });
    }
    Some(if step.starts_with("Downloading Codex") { CodexStep::Download } else { CodexStep::Other })
}

/// Сколько уже скачано: архив в <temp>/codex-install-*/codex-package-*.tar.gz.
fn archive_size(temp: &Path) -> u64 {
    let entries = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    let is_package = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("codex-package-") && n.ends_with(".tar.gz"));
    let folders = entries(temp);
    folders.iter().flat_map(|d| entries(d)).filter(is_package).filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum()
}

// ---------- общее ----------

pub(super) fn powershell(system_root: &Path) -> PathBuf {
    system_root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe")
}

fn percent(done: u64, total: Option<u64>) -> Option<u8> {
    total.filter(|&t| t > 0).map(|t| (done.saturating_mul(100) / t).min(100) as u8)
}

pub(super) fn proxy_env(proxy: &str) -> Vec<(&'static str, String)> {
    vec![("HTTPS_PROXY", proxy.to_string()), ("HTTP_PROXY", proxy.to_string()), ("NO_PROXY", NO_PROXY_LIST.to_string())]
}

pub(super) fn signed_by(machine: &dyn Machine, file: &Path, expected: &str) -> Result<(), String> {
    // файл мог исчезнуть: так поступает антивирус
    if !file.is_file() {
        return Err(ANTIVIRUS.into());
    }
    match machine.signer(file) {
        Ok(signer) if signer == expected => Ok(()),
        _ => Err("Подпись скачанного файла не прошла проверку, поэтому он не запускался. Попробуйте позже; если повторится, проверьте, не подменяет ли соединение антивирус или прокси.".into()),
    }
}

/// Ждёт конца программы. Возвращает код выхода и последние строки вывода.
pub(super) async fn wait(running: &mut dyn Running) -> (i32, Vec<String>) {
    let mut kept: Vec<String> = Vec::new();
    loop {
        let code = running.exit();
        kept.extend(running.lines());
        let excess = kept.len().saturating_sub(200);
        kept.drain(..excess);
        if let Some(code) = code {
            return (code, kept);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn finished(code: i32, output: &[String]) -> Result<(), String> {
    if code == 0 {
        return Ok(());
    }
    Err(explain_output(output))
}

/// Что пошло не так, по выводу установщика.
fn explain_output(output: &[String]) -> String {
    let text = output.join("\n").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["running scripts is disabled", "constrainedlanguage", "constrained language", "pssecurityexception", "group policy", "blocked by your", "this program is blocked", "application control"]) {
        return POLICY.into();
    }
    if has(&["virus", "potentially unwanted", "scriptcontainedmaliciouscontent", "malicious content"]) {
        return ANTIVIRUS.into();
    }
    if has(&["not enough space", "disk full", "enospc", "insufficient disk"]) {
        return NO_SPACE.into();
    }
    if has(&["not available in your region", "unsupported country", "supported-countries"]) {
        return REGION.into();
    }
    if has(&["ssl/tls", "certificate"]) {
        return HTTPS_REPLACED.into();
    }
    if has(&["unable to connect", "could not be resolved", "timed out", "connection was closed", "econnrefused", "econnreset", "etimedout", "502", "503"]) {
        return NO_LINK.into();
    }
    let last = output.iter().rev().map(|l| l.trim()).find(|l| !l.is_empty()).unwrap_or("без объяснений");
    format!("Установщик завершился с ошибкой: {}. Попробуйте ещё раз.", last.chars().take(200).collect::<String>().trim_end_matches('.'))
}

const NO_SPACE: &str = "Не хватает места на диске. Освободите место и попробуйте снова.";
const NO_LINK: &str = "Нет связи с сервером через прокси. Проверьте интернет и прокси и попробуйте ещё раз.";
const REGION: &str = "Сервис недоступен из страны прокси. Выберите прокси в другой стране и попробуйте снова.";
const HTTPS_REPLACED: &str = "Кто-то подменяет защищённое соединение, обычно это антивирус с проверкой HTTPS. Отключите в нём проверку HTTPS и попробуйте снова.";
const ANTIVIRUS: &str = "Антивирус удалил или не дал запустить файл. Добавьте AIRoute в исключения антивируса и попробуйте снова.";
const POLICY: &str = "Запуск установщика запрещён политикой этого компьютера. Обратитесь к тому, кто им управляет.";
pub(super) const BAD_ANSWER: &str = "Сервер прислал неожиданный ответ. Попробуйте позже.";
pub(super) const TOO_LONG: &str = "Установка идёт слишком долго, поэтому остановлена. Проверьте скорость прокси и попробуйте снова.";
pub(super) const NOT_THERE: &str = "Установщик закончил, но программа не появилась. Проверьте, не удалил ли её антивирус, и попробуйте снова.";

/// Ошибка диска или запуска программы.
pub(super) fn file_error(e: &std::io::Error) -> String {
    #[cfg(target_os = "macos")]
    match e.raw_os_error() {
        // ENOSPC, EDQUOT
        Some(28 | 69) => NO_SPACE.into(),
        // EPERM, EACCES
        Some(1 | 13) => "macOS не дала записать или запустить файл. Проверьте права на папку и попробуйте снова.".into(),
        _ => format!("Ошибка на этом компьютере: {e}. Попробуйте ещё раз."),
    }
    #[cfg(not(target_os = "macos"))]
    match e.raw_os_error() {
        // диск полон
        Some(39 | 112) => NO_SPACE.into(),
        // ERROR_VIRUS_INFECTED, ERROR_VIRUS_DELETED
        Some(225 | 226) => ANTIVIRUS.into(),
        // запрет политикой ограниченных программ и контролем приложений
        Some(1260 | 4551) => POLICY.into(),
        Some(5) => "Windows не дала записать или запустить файл. Обычно это антивирус или политика компьютера: проверьте их и попробуйте снова.".into(),
        _ => format!("Ошибка на этом компьютере: {e}. Попробуйте ещё раз."),
    }
}

fn http_error(e: &reqwest::Error) -> String {
    let details = format!("{e:?}").to_lowercase();
    if details.contains("certificate") || details.contains("unknownissuer") {
        return HTTPS_REPLACED.into();
    }
    NO_LINK.into()
}

pub(super) fn client(proxy: &str) -> Result<reqwest::Client, String> {
    let proxy = reqwest::Proxy::all(proxy).map_err(|e| http_error(&e))?;
    let builder = reqwest::Client::builder().proxy(proxy).connect_timeout(Duration::from_secs(30)).user_agent("AIRoute");
    builder.build().map_err(|e| http_error(&e))
}

pub(super) async fn get(http: &reqwest::Client, url: &str) -> Result<reqwest::Response, String> {
    let response = tokio::time::timeout(STALL, http.get(url).send()).await.map_err(|_| NO_LINK.to_string())?.map_err(|e| http_error(&e))?;
    let status = response.status().as_u16();
    match status {
        200..=299 => Ok(response),
        403 | 451 => Err(REGION.into()),
        502..=504 => Err(NO_LINK.into()),
        _ => Err(format!("Сервер ответил ошибкой {status}. Попробуйте позже.")),
    }
}

/// Небольшой файл целиком: версия, манифест, установщик.
pub(super) async fn get_bytes(http: &reqwest::Client, url: &str) -> Result<Vec<u8>, String> {
    let mut response = get(http, url).await?;
    let mut body = Vec::new();
    while let Some(chunk) = next_chunk(&mut response).await? {
        body.extend_from_slice(&chunk);
        if body.len() > 4 << 20 {
            return Err(BAD_ANSWER.into());
        }
    }
    Ok(body)
}

async fn next_chunk(response: &mut reqwest::Response) -> Result<Option<impl std::ops::Deref<Target = [u8]>>, String> {
    tokio::time::timeout(STALL, response.chunk()).await.map_err(|_| NO_LINK.to_string())?.map_err(|e| http_error(&e))
}

/// Размер файла на сервере; None — не сказал, тогда без процентов.
async fn size_of(http: &reqwest::Client, url: &str) -> Option<u64> {
    let response = tokio::time::timeout(Duration::from_secs(20), http.head(url).send()).await.ok()?.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.headers().get("content-length")?.to_str().ok()?.parse().ok()
}

/// Скачивает ответ в файл, сообщая проценты. Возвращает SHA-256.
pub(super) async fn download(mut response: reqwest::Response, file: &Path, progress: Progress<'_>) -> Result<String, String> {
    let total = response.content_length();
    let mut out = std::fs::File::create(file).map_err(|e| file_error(&e))?;
    let (mut hash, mut done, mut told) = (Sha256::new(), 0u64, percent(0, total));
    progress(Stage::Download, told);
    while let Some(chunk) = next_chunk(&mut response).await? {
        out.write_all(&chunk).map_err(|e| file_error(&e))?;
        hash.update(&chunk[..]);
        done += chunk.len() as u64;
        let now = percent(done, total);
        if now != told {
            told = now;
            progress(Stage::Download, now);
        }
    }
    if total.is_some_and(|t| done < t) {
        return Err(NO_LINK.into());
    }
    out.sync_all().map_err(|e| file_error(&e))?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
pub(super) mod tests;
