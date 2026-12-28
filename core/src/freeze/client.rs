//! Сторож глазами программы: запустить, спросить, заметить, что его не стало, и запустить снова.
//! Все вызовы ограничены по времени: зависший сторож снимается, а всё, что он держал, отпускается.

use super::proto::{Reply, Request};
use super::rules::Rules;
use crate::link::{Freeze, FrozenView};
#[cfg(windows)]
use crate::platform::Watched;
use std::io::{BufRead, BufReader, Write};
#[cfg(target_os = "macos")]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Первый проход по правилам спрашивает путь каждого процесса, поэтому запас большой.
const ANSWER: Duration = Duration::from_secs(10);
/// Первый запуск только что установленного exe антивирус может держать дольше.
const START: Duration = Duration::from_secs(30);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Line {
    /// Пишет отдельный поток: зависший сторож не читает, и запись встала бы вместе с тем, кто просит.
    requests: Sender<String>,
    replies: Receiver<String>,
    #[cfg(windows)]
    process: Watched,
    /// Сторож — прямой потомок программы: убитого надо забрать, иначе он останется записью в списке процессов.
    #[cfg(target_os = "macos")]
    process: Mutex<std::process::Child>,
    pid: u32,
}

impl Line {
    fn ask(&self, request: &Request) -> Option<Reply> {
        self.requests.send(serde_json::to_string(request).ok()?).ok()?;
        serde_json::from_str(&self.replies.recv_timeout(ANSWER).ok()?).ok()
    }

    #[cfg(windows)]
    fn alive(&self) -> bool {
        !self.process.ends_within(Duration::ZERO)
    }

    #[cfg(windows)]
    fn end(&self) {
        self.process.kill();
        self.process.ends_within(Duration::from_secs(1));
    }

    #[cfg(target_os = "macos")]
    fn alive(&self) -> bool {
        matches!(crate::lock(&self.process).try_wait(), Ok(None))
    }

    /// Снять зависшего и отпустить то, что он держал.
    #[cfg(target_os = "macos")]
    fn end(&self) {
        let mut process = crate::lock(&self.process);
        let _ = process.kill();
        let _ = process.wait();
        super::macos::recover();
    }

    /// Дождаться ухода после прощания.
    fn leave(self) {
        #[cfg(windows)]
        {
            let process = self.process;
            drop((self.requests, self.replies));
            process.ends_within(Duration::from_secs(1));
        }
        #[cfg(target_os = "macos")]
        {
            let mut process = self.process.into_inner().unwrap_or_else(|e| e.into_inner());
            drop((self.requests, self.replies));
            let started = std::time::Instant::now();
            // оставшийся отдавать PAC переживёт программу: его не ждём и не снимаем
            while matches!(process.try_wait(), Ok(None)) && started.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

pub struct GuardClient {
    exe: PathBuf,
    /// С чем запускать программу заново после сбоя.
    restart: Vec<String>,
    /// Порт релея: сторожу он нужен, когда настройки после сбоя не читаются. 0 — ещё не знаем.
    port: AtomicU16,
    line: Mutex<Option<Line>>,
}

impl GuardClient {
    pub fn new(exe: PathBuf, restart: Vec<String>) -> GuardClient {
        // прошлый сторож мог погибнуть вместе с программой
        #[cfg(target_os = "macos")]
        super::macos::recover();
        GuardClient { exe, restart, port: AtomicU16::new(0), line: Mutex::new(None) }
    }

    /// Сторож узнаёт порт при запуске и со следующей просьбой `keep`.
    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::SeqCst);
    }

    fn ping(&self) -> Request {
        Request::Ping { port: self.port.load(Ordering::SeqCst) }
    }

    fn connect(&self) -> Result<Line, String> {
        let failed = |e: std::io::Error| format!("сторож не запустился: {e}");
        let mut command = Command::new(&self.exe);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        command.arg("--launch").creation_flags(CREATE_NO_WINDOW);
        // своей группой: переживает принудительное завершение программы
        #[cfg(target_os = "macos")]
        command.arg0(super::guard::NAME).arg("--serve").process_group(0);
        let mut launcher = command.arg(std::process::id().to_string()).spawn().map_err(failed)?;
        let (Some(mut input), Some(output)) = (launcher.stdin.take(), launcher.stdout.take()) else { return Err("сторож не запустился".into()) };
        let (requests, outgoing) = channel::<String>();
        std::thread::spawn(move || {
            // конец очереди закрывает трубу: по этому сторож узнаёт, что программы не стало
            for line in outgoing {
                if writeln!(input, "{line}").and_then(|()| input.flush()).is_err() {
                    break;
                }
            }
        });
        let (incoming, replies) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                let Ok(line) = line else { break };
                if incoming.send(line).is_err() {
                    break;
                }
            }
        });
        // в Windows это запускающая копия, она выходит сразу
        #[cfg(windows)]
        let _ = launcher.wait();
        let greeting = Request::Hello { restart: self.restart.clone(), port: self.port.load(Ordering::SeqCst) };
        requests.send(serde_json::to_string(&greeting).unwrap_or_default()).map_err(|e| e.to_string())?;
        let hello = replies.recv_timeout(START).ok().and_then(|l| serde_json::from_str::<Reply>(&l).ok());
        #[cfg(target_os = "macos")]
        if hello.is_none() {
            let _ = launcher.kill();
            let _ = launcher.wait();
        }
        let hello = hello.ok_or("сторож не ответил")?;
        #[cfg(windows)]
        let process = Watched::open(hello.pid).ok_or("сторож не ответил")?;
        #[cfg(target_os = "macos")]
        let process = Mutex::new(launcher);
        Ok(Line { requests, replies, process, pid: hello.pid })
    }

    /// Просьба к сторожу. `start` — запустить его, если не работает: ради разморозки запускать незачем,
    /// вместе с прежним сторожем всё уже разморожено.
    fn request(&self, request: &Request, start: bool) -> Result<Option<Reply>, String> {
        let mut line = crate::lock(&self.line);
        // второй раз — когда прежний сторож оказался мёртвым или завис
        for _ in 0..2 {
            if line.as_ref().is_some_and(|l| !l.alive()) {
                *line = None;
                // сторожа не стало: замороженное им само не оттает
                #[cfg(target_os = "macos")]
                super::macos::recover();
            }
            if line.is_none() {
                if !start {
                    return Ok(None);
                }
                *line = Some(self.connect()?);
            }
            let Some(current) = line.as_ref() else { break };
            if let Some(reply) = current.ask(request) {
                return Ok(Some(reply));
            }
            current.end();
            *line = None;
        }
        Err("сторож не отвечает".into())
    }

    /// Запускает сторожа, если он ещё не работает.
    pub fn keep(&self) -> Result<(), String> {
        self.request(&self.ping(), true).map(drop)
    }

    pub fn freeze(&self, rules: Rules) -> Result<Reply, String> {
        self.request(&Request::Freeze { rules }, true).map(Option::unwrap_or_default)
    }

    /// Сколько процессов отпущено.
    pub fn thaw(&self) -> usize {
        self.request(&Request::Thaw, false).ok().flatten().map_or(0, |r| r.thawed)
    }

    pub fn frozen(&self) -> Vec<FrozenView> {
        self.request(&self.ping(), false).ok().flatten().map_or_else(Vec::new, |r| r.views())
    }

    /// Номер процесса работающего сторожа.
    pub fn pid(&self) -> Option<u32> {
        crate::lock(&self.line).as_ref().filter(|l| l.alive()).map(|l| l.pid)
    }

    /// Программа закрывается штатно: всё отпустить и дождаться ухода сторожа, чтобы его exe не мешал установщику.
    /// Если настройки Windows вернуть не удалось, сторож останется отдавать PAC.
    pub fn dismiss(&self) {
        let Some(line) = crate::lock(&self.line).take() else { return };
        let _ = line.ask(&Request::Bye);
        line.leave();
    }
}

/// Заморозка для связи. Правила спрашиваются при каждой заморозке: включённые программы и их папки меняются.
pub struct GuardFreezer {
    guard: Arc<GuardClient>,
    rules: Box<dyn Fn() -> Rules + Send + Sync>,
    log: fn(&str),
    failing: Mutex<bool>,
}

impl GuardFreezer {
    pub fn new(guard: Arc<GuardClient>, rules: impl Fn() -> Rules + Send + Sync + 'static, log: fn(&str)) -> GuardFreezer {
        GuardFreezer { guard, rules: Box::new(rules), log, failing: Mutex::new(false) }
    }
}

impl Freeze for GuardFreezer {
    fn freeze(&self) -> Vec<FrozenView> {
        let rules = (self.rules)();
        if rules.is_empty() {
            self.guard.thaw();
            return vec![];
        }
        let answer = self.guard.freeze(rules);
        let mut failing = crate::lock(&self.failing);
        match answer {
            Ok(reply) => {
                *failing = false;
                reply.problems.iter().for_each(|p| (self.log)(p));
                reply.views()
            }
            Err(e) => {
                // связь просит каждые две секунды: о неудаче говорим один раз
                if !std::mem::replace(&mut *failing, true) {
                    (self.log)(&format!("программы не заморожены: {e}"));
                }
                vec![]
            }
        }
    }

    fn thaw(&self) -> usize {
        self.guard.thaw()
    }
}

impl Drop for GuardFreezer {
    fn drop(&mut self) {
        self.guard.thaw();
    }
}
