//! Процесс-сторож `airoute-guard`. Два дела. Пока программа жива, он один держит описатели замороженных
//! процессов и отвечает ей по трубам. Когда программы не стало, он всё отпускает, отдаёт PAC вместо неё
//! (airoute_core::relay::stand_in) и после сбоя запускает её снова.
//!
//! Что бы ни случилось с самим сторожем, всё разморозится: в Windows заморозка держится открытыми описателями, а
//! в macOS рядом стоит «мертвая рука» (`--deadman`), которая продолжает остановленное, когда сторожа не стало.

use super::holder::Holder;
use super::proto::{Reply, Request};
use crate::config::{self, Config};
#[cfg(target_os = "macos")]
use super::macos::{self, Watched};
use crate::platform::{self, SessionEnd};
#[cfg(windows)]
use crate::platform::Watched;
use crate::relay::{guard_serves, stand_in};
use std::io::{BufRead, Write};
#[cfg(target_os = "macos")]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Как часто искать новые программы, пока есть что замораживать.
const SCAN_MS: u64 = 500;
/// Столько без просьб связи при замороженных процессах — и они отпускаются: она зависла. Связь просит заморозить
/// каждые 2 секунды, это и есть сердцебиение; `ping` сторожа релея им не считается — он идёт и при зависшей связи.
/// Время сна компьютера не считается.
const SILENCE_MS: u64 = 10_000;
/// Не больше стольких перезапусков после сбоя за десять минут: программа, падающая на старте, не должна крутиться.
const RESTARTS: usize = 3;
const RESTART_WINDOW: i64 = 600;

#[cfg(windows)]
const DETACHED_PROCESS: u32 = 0x0000_0008;
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
#[cfg(windows)]
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// Точка входа exe сторожа. `--launch <pid>` — просит программа; `--serve <pid>` — сам сторож.
#[cfg(windows)]
pub fn run() {
    let mut args = std::env::args().skip(1);
    let (mode, parent) = (args.next(), args.next().and_then(|a| a.parse::<u32>().ok()));
    match (mode.as_deref(), parent) {
        (Some("--launch"), Some(parent)) => launch(parent),
        (Some("--serve"), Some(parent)) => serve(parent),
        // запущенный руками ничего не делает
        _ => {}
    }
}

#[cfg(windows)]
/// Запускает настоящего сторожа и сразу выходит: тот остаётся без родителя, и «Завершить дерево процессов» программы
/// до него не доходит. Трубы программы достаются ему по наследству.
fn launch(parent: u32) {
    let Ok(me) = std::env::current_exe() else { return };
    let mut command = Command::new(me);
    command.arg("--serve").arg(parent.to_string()).stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::null());
    if let Err(e) = spawn_outside(&mut command) {
        log(&format!("не запустился: {e}"));
    }
}

#[cfg(windows)]
/// Отдельной группой и вне задания родителя, если задание это разрешает.
fn spawn_outside(command: &mut Command) -> std::io::Result<()> {
    let own = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    command.creation_flags(own | CREATE_BREAKAWAY_FROM_JOB).spawn().or_else(|_| command.creation_flags(own).spawn()).map(drop)
}

/// Точка входа сторожа macOS. `--serve <pid>` — просит программа; `--deadman <pid>` — сторож для своей страховки.
#[cfg(target_os = "macos")]
pub fn run() {
    let mut args = std::env::args().skip(1);
    let (mode, pid) = (args.next(), args.next().and_then(|a| a.parse::<u32>().ok()));
    match (mode.as_deref(), pid) {
        (Some("--serve"), Some(parent)) => serve(parent),
        (Some("--deadman"), Some(guard)) => deadman(guard),
        // запущенный руками ничего не делает
        _ => {}
    }
}

/// «Мертвая рука»: ждёт конца трубы от сторожа и продолжает всё, что тот оставил остановленным.
#[cfg(target_os = "macos")]
fn deadman(guard: u32) {
    // SAFETY: только пропуск сигналов
    unsafe {
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::signal(sig, libc::SIG_IGN);
        }
    }
    let mut said = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::stdin().lock(), &mut said);
    let resumed = macos::recover_owner(guard);
    if resumed > 0 {
        log(&format!("сторожа не стало: отпущено процессов: {resumed}"));
    }
    // уходящий сам сторож прощается; молчаливый конец трубы — его убили
    if said.is_empty() {
        if let Some(host) = HOST.get() {
            (host.orphaned)();
        }
    }
}

/// Имя в списке процессов (`ps`), чтобы сторожа было видно.
#[cfg(target_os = "macos")]
pub(super) const NAME: &str = "AIRouteGuard";

/// Отпустить «мертвую руку»: сторож уходит сам.
#[cfg(target_os = "macos")]
fn dismiss_deadman(hand: Option<std::process::Child>) {
    if let Some(mut hand) = hand {
        if let Some(mut pipe) = hand.stdin.take() {
            let _ = pipe.write_all(b"done");
        }
        let _ = hand.wait();
    }
}

/// Держит «мертвую руку» живой. Труба закрывается сама, как бы сторож ни кончился.
#[cfg(target_os = "macos")]
fn keep_deadman(hand: &mut Option<std::process::Child>) -> bool {
    if hand.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
        return true;
    }
    let Ok(me) = std::env::current_exe() else { return false };
    let mut command = Command::new(me);
    command.arg0(NAME).arg("--deadman").arg(std::process::id().to_string()).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    *hand = command.process_group(0).spawn().ok();
    hand.is_some()
}

/// Конец сеанса и `kill`: сначала отпустить замороженное. Маску сигналов наследуют все потоки, поэтому зовётся
/// до первого из них; запускаемым программам std возвращает пустую.
#[cfg(target_os = "macos")]
fn watch_termination(mut leave: impl FnMut() -> bool + Send + 'static) {
    // SAFETY: набор сигналов заполняется до использования
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, sig);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        std::thread::spawn(move || {
            let mut got = 0;
            while libc::sigwait(&set, &mut got) == 0 {
                if leave() {
                    std::process::exit(0);
                }
            }
        });
    }
}

/// Отметка о сбое, которую программа оставляет перед гибелью.
#[cfg(target_os = "macos")]
fn marker_path() -> std::path::PathBuf {
    config::app_dir().join("crashed")
}

/// Оставить отметку о сбое (из перехватчика паники).
#[cfg(target_os = "macos")]
pub fn crash_marker() -> std::path::PathBuf {
    marker_path()
}

/// Владелец сторожа macOS, у которого вместо `after` своя политика: служба приложения (mac-backend).
/// Её перезапускает само приложение, а настройки при конце сеанса возвращать, кроме неё и сторожа, некому.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy)]
pub struct GuardHost {
    /// Служба пропала без прощания. Аргумент — порт релея с её слов, 0 — не называла.
    pub gone: fn(u16),
    /// Пришёл сигнал завершения; замороженное уже отпущено. false — не выходить: сторож держит порт.
    pub terminated: fn() -> bool,
    /// Зовётся в «мертвой руке», когда сторож умер не сам (`kill -9`): пора поставить нового.
    pub orphaned: fn(),
}

/// То же, что `run`, с политикой владельца.
#[cfg(target_os = "macos")]
pub fn run_with(host: GuardHost) {
    let _ = HOST.set(host);
    run();
}

#[cfg(target_os = "macos")]
static HOST: std::sync::OnceLock<GuardHost> = std::sync::OnceLock::new();

struct State {
    holder: Holder,
    /// Windows спросила о конце сеанса: больше не замораживать.
    ending: bool,
}

fn serve(parent_pid: u32) {
    platform::ask_first_at_shutdown();
    let state = Arc::new(Mutex::new(State { holder: Holder::default(), ending: false }));
    #[cfg(target_os = "macos")]
    {
        let now = state.clone();
        watch_termination(move || {
            crate::lock(&now).holder.thaw();
            HOST.get().is_none_or(|host| (host.terminated)())
        });
        // предки берутся, пока все живы; оставшееся от погибших сторожей отпускается
        macos::shield();
        macos::recover();
        // отметка от прошлого раза не должна выглядеть новым сбоем
        let _ = std::fs::remove_file(marker_path());
    }
    #[cfg(target_os = "macos")]
    let mut hand = None;
    // номер не успеет достаться другому: программа только что запустила нас и ждёт ответа
    let parent = Watched::open(parent_pid);
    let image = parent.as_ref().map(Watched::image).unwrap_or_default();
    let myself = Watched::open(std::process::id());
    let own_image = myself.as_ref().map(Watched::image).unwrap_or_default();
    let standing_in = Arc::new(AtomicBool::new(false));
    watch_session(state.clone(), standing_in.clone());

    let (lines, asked) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });

    let mut restart = vec![];
    // порт релея со слов программы: настройки после сбоя могут не читаться
    let mut told = 0;
    let mut bye = false;
    let (mut heard, mut scanned) = (platform::awake_ms(), platform::awake_ms());
    loop {
        let active = crate::lock(&state).holder.active();
        let line = if active {
            let due = (scanned + SCAN_MS).saturating_sub(platform::awake_ms());
            asked.recv_timeout(Duration::from_millis(due))
        } else {
            asked.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match line {
            Ok(line) => {
                let Ok(request) = serde_json::from_str::<Request>(&line) else { continue };
                let mut reply = Reply { pid: std::process::id(), ..Reply::default() };
                let mut now = crate::lock(&state);
                let heartbeat = matches!(request, Request::Freeze { .. } | Request::Thaw);
                if let Request::Hello { port, .. } | Request::Ping { port } = &request {
                    if *port > 0 {
                        told = *port;
                    }
                }
                match request {
                    Request::Hello { restart: args, .. } => restart = args,
                    Request::Freeze { rules } => {
                        // без страховки не замораживаем: само не оттает
                        #[cfg(target_os = "macos")]
                        let safe = keep_deadman(&mut hand);
                        #[cfg(windows)]
                        let safe = true;
                        if !safe {
                            reply.problems.push("программы не заморожены: не запустилась страховка сторожа".into());
                        } else if !now.ending {
                            reply.problems = now.holder.freeze(rules);
                            scanned = platform::awake_ms();
                        }
                    }
                    Request::Thaw => reply.thawed = now.holder.thaw(),
                    Request::Ping { .. } => {}
                    Request::Bye => {
                        bye = true;
                        reply.thawed = now.holder.thaw();
                    }
                }
                reply.frozen = now.holder.frozen().into_iter().map(|v| (v.id.as_str().into(), v.name, v.processes)).collect();
                drop(now);
                // молчание считается с ответа: долгий первый проход — не молчание программы
                if heartbeat {
                    heard = platform::awake_ms();
                }
                for problem in &reply.problems {
                    log(problem);
                }
                let mut out = std::io::stdout().lock();
                let text = serde_json::to_string(&reply).unwrap_or_default();
                if writeln!(out, "{text}").and_then(|()| out.flush()).is_err() || bye {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let now_ms = platform::awake_ms();
                // сам сторож долго не работал (компьютер завис или гибернация): молчание программы не считается
                if now_ms.saturating_sub(scanned) > SILENCE_MS / 2 {
                    heard = now_ms;
                }
                let mut now = crate::lock(&state);
                if now_ms.saturating_sub(heard) > SILENCE_MS {
                    let thawed = now.holder.thaw();
                    if thawed > 0 {
                        log(&format!("AIRoute молчит {} секунд: отпущено процессов: {thawed}", SILENCE_MS / 1000));
                    }
                } else {
                    for problem in now.holder.pass() {
                        log(&problem);
                    }
                }
                scanned = now_ms;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let ending = {
        let mut now = crate::lock(&state);
        now.holder.thaw();
        now.ending
    };
    #[cfg(target_os = "macos")]
    dismiss_deadman(hand);
    #[cfg(target_os = "macos")]
    if let Some(host) = HOST.get() {
        if !bye && parent.as_ref().is_none_or(|p| p.ends_within(Duration::from_secs(5))) {
            // пока порт держится, убитого сторожа должен кто-то заменить
            let mut hand = None;
            keep_deadman(&mut hand);
            (host.gone)(told);
            dismiss_deadman(hand);
        }
        return;
    }
    // установщик переименовывает работающего сторожа перед заменой файлов: тогда программу запустит он сам
    let replaced = myself.as_ref().is_some_and(|me| me.image() != own_image);
    after(parent, &image, &restart, told, bye, ending || replaced, &standing_in);
}

/// Папка настроек проверки: только в отладочной сборке и только с AIROUTE_HOME. Сторож проверки не читает и не
/// меняет настройки Windows: на что они указывают, говорит файл `announced` в этой папке.
fn test_home() -> Option<std::path::PathBuf> {
    std::env::var_os("AIROUTE_HOME").filter(|_| cfg!(debug_assertions)).map(Into::into)
}

/// Указывает ли Windows на PAC этого порта.
fn points_here(port: u16) -> bool {
    match test_home() {
        Some(home) => home.join("announced").exists(),
        None => platform::pac_announced(port),
    }
}

/// Трубы закрылись: программа выходит, упала, её сняли — или сама закрыла сторожа. `stay` — запускать заново нельзя:
/// кончается сеанс Windows или идёт обновление.
fn after(parent: Option<Watched>, image: &str, restart: &[String], told: u16, bye: bool, stay: bool, standing_in: &AtomicBool) {
    // попрощавшуюся не ждём: она сама ждёт ухода сторожа
    let ended = bye || parent.as_ref().is_none_or(|p| p.ends_within(Duration::from_secs(5)));
    // жива и не прощалась: сама закрыла трубы, подменять и перезапускать некого
    if !ended {
        return;
    }
    let code = parent.as_ref().and_then(Watched::exit_code);
    #[cfg(windows)]
    let broke = code.is_some_and(crashed);
    // кода выхода нет: сбой — только если программа оставила отметку
    #[cfg(target_os = "macos")]
    let broke = std::fs::remove_file(marker_path()).is_ok();
    let again = !bye && !stay && !image.is_empty() && broke && allow_restart();
    if !bye {
        let code = code.map_or_else(|| "неизвестен".into(), |c| format!("0x{c:08X}"));
        log(&format!("AIRoute закрылся без прощания, код выхода {code}{}", if again { ": запускаю снова" } else { "" }));
    }
    let port = if told > 0 { told } else { Config::load().unwrap_or_default().relay_port };
    let announced = move || points_here(port);
    let restarting = again.then(|| {
        let (image, restart) = (image.to_string(), restart.to_vec());
        std::thread::spawn(move || {
            // сначала занять порт под PAC: новая копия сама попросит его вернуть
            for _ in 0..150 {
                if guard_serves(port) || !announced() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let mut command = Command::new(image);
            command.args(restart).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(windows)]
            let started = spawn_outside(&mut command);
            #[cfg(target_os = "macos")]
            let started = command.process_group(0).spawn();
            if let Err(e) = started {
                log(&format!("перезапустить AIRoute не удалось: {e}"));
            }
        })
    });
    if announced() {
        log(&format!("настройки системы не возвращены: отдаю файл автонастройки на порту {port}"));
        standing_in.store(true, Ordering::SeqCst);
        stand_in(port, announced);
        log("порт отпущен, сторож закончил работу");
    }
    if let Some(thread) = restarting {
        let _ = thread.join();
    }
}

/// Конец сеанса: сначала отпустить замороженное, иначе оно задержит выключение. Пока сторож стоит вместо программы,
/// на нём и возврат настроек Windows.
fn watch_session(state: Arc<Mutex<State>>, standing_in: Arc<AtomicBool>) {
    platform::on_session(move |what| match what {
        SessionEnd::Asked => {
            let mut now = crate::lock(&state);
            now.ending = true;
            now.holder.thaw();
        }
        SessionEnd::Cancelled => crate::lock(&state).ending = false,
        SessionEnd::Ending => {
            if standing_in.load(Ordering::SeqCst) && test_home().is_none() {
                let msgs = crate::apply::suspend(&Config::load().unwrap_or_default());
                for m in &msgs {
                    log(&format!("конец сеанса: {m}"));
                }
                // всё возвращено: после перезагрузки запускать AIRoute незачем
                if msgs.is_empty() {
                    let _ = platform::keep_run_once(false);
                }
            }
        }
    });
}

#[cfg(any(windows, test))]
/// Сбой это или программу закрыл человек. Диспетчер задач и taskkill дают код 1, Stop-Process — -1, Ctrl+C —
/// 0xC000013A: это нарочно. Исключения Windows, паника Rust (101) и abort — сбой.
fn crashed(code: u32) -> bool {
    match code {
        0xC000_013A | 0xFFFF_FFFF => false,
        3 | 101 | 0x4000_0015 | 0x8000_0003 => true,
        code => code >= 0xC000_0000,
    }
}

/// Можно ли перезапустить ещё раз: `history` — когда перезапускали (секунды).
fn under_limit(history: &[i64], now: i64) -> bool {
    history.iter().filter(|&&at| (0..RESTART_WINDOW).contains(&(now - at))).count() < RESTARTS
}

fn restarts_file() -> std::path::PathBuf {
    config::app_dir().join("guard-restarts.txt")
}

/// Когда перезапускали за последние десять минут.
fn restarts(now: i64) -> Vec<i64> {
    let text = std::fs::read_to_string(restarts_file()).unwrap_or_default();
    text.lines().filter_map(|l| l.parse().ok()).filter(|at| (0..RESTART_WINDOW).contains(&(now - at))).collect()
}

/// Запустит ли сторож программу после сбоя ещё раз.
pub fn restarts_left() -> bool {
    let now = chrono::Utc::now().timestamp();
    under_limit(&restarts(now), now)
}

/// Отмечает перезапуск в файле рядом с настройками: сторож после перезапуска уже другой.
fn allow_restart() -> bool {
    let now = chrono::Utc::now().timestamp();
    let mut history = restarts(now);
    if !under_limit(&history, now) {
        log("AIRoute падает слишком часто: больше не запускаю");
        return false;
    }
    history.push(now);
    let _ = std::fs::write(restarts_file(), history.iter().map(|at| format!("{at}\n")).collect::<String>());
    true
}

/// Строка в service.log, как у программы.
fn log(text: &str) {
    let line = format!("{} сторож: {text}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(config::log_path()) {
        let _ = file.write_all(line.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crash_is_told_from_a_deliberate_end() {
        for crash in [0xC000_0005, 0xC000_00FD, 0xC000_0409, 0xC000_0374, 0xE06D_7363, 101, 3, 0x4000_0015, 0x8000_0003] {
            assert!(crashed(crash), "{crash:#x}");
        }
        // выход, Диспетчер задач, taskkill, Stop-Process, Ctrl+C, выход из Windows
        for on_purpose in [0, 1, 0xFFFF_FFFF, 0xC000_013A, 0x4001_0004, 2] {
            assert!(!crashed(on_purpose), "{on_purpose:#x}");
        }
    }

    #[test]
    fn a_program_that_keeps_crashing_is_left_closed() {
        assert!(under_limit(&[], 1000));
        assert!(under_limit(&[999, 998], 1000));
        assert!(!under_limit(&[999, 998, 997], 1000));
        assert!(under_limit(&[399, 398, 397], 1000), "старые перезапуски не считаются");
    }
}
