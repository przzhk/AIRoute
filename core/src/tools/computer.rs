//! Настоящий компьютер для установки: подпись, место на диске, запуск установщика, PATH.

use super::install::{Machine, Run, Running};
use crate::{integrations, platform};
use airoute_contract::AppId;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub struct ThisComputer;

impl Machine for ThisComputer {
    fn signer(&self, file: &Path) -> Result<String, String> {
        platform::file_signer(file)
    }

    fn free_space(&self, dir: &Path) -> Option<u64> {
        platform::free_space(dir)
    }

    fn start(&self, run: Run) -> std::io::Result<Box<dyn Running>> {
        Ok(if run.elevated { Box::new(Elevated::start(run)) } else { Box::new(Process::start(run)?) })
    }

    fn add_to_path(&self, dir: &Path) -> Result<(), String> {
        integrations::user_path_append(dir)
    }

    fn can_elevate(&self) -> bool {
        platform::elevates_as_self()
    }

    fn installed(&self, app: AppId) -> bool {
        platform::installed_apps().get(app.as_str()) == Some(&true)
    }
}

/// Программа с правами администратора. Отдельный поток: вопрос Windows ждёт человека. Отказ или сбой запуска — код
/// ошибки Windows вместо кода выхода.
struct Elevated(Receiver<i32>);

impl Elevated {
    fn start(run: Run) -> Elevated {
        let (to, from) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let code = platform::run_elevated(&run.program, &run.args, &run.dir).unwrap_or_else(|e| e.raw_os_error().unwrap_or(-1) as u32);
            to.send(code as i32)
        });
        Elevated(from)
    }
}

impl Running for Elevated {
    fn lines(&mut self) -> Vec<String> {
        Vec::new()
    }

    fn exit(&mut self) -> Option<i32> {
        match self.0.try_recv() {
            Ok(code) => Some(code),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(-1),
        }
    }
}

/// Запущенная программа: вывод читают отдельные потоки, чтобы она не остановилась на полной трубе.
struct Process {
    child: Child,
    lines: Receiver<String>,
    readers: Vec<JoinHandle<()>>,
    code: Option<i32>,
}

fn read_lines(pipe: impl Read + Send + 'static, to: Sender<String>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(pipe);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&line).trim_end().to_string();
            if to.send(text).is_err() {
                break;
            }
            line.clear();
        }
    })
}

impl Process {
    fn start(run: Run) -> std::io::Result<Process> {
        let mut command = Command::new(&run.program);
        command.args(&run.args).current_dir(&run.dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for name in &run.env_remove {
            command.env_remove(name);
        }
        command.envs(run.env.iter().map(|(k, v)| (*k, v.as_str())));
        platform::hide_console(&mut command);
        let mut child = command.spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            let input = run.input;
            std::thread::spawn(move || stdin.write_all(&input));
        }
        let (to, lines) = std::sync::mpsc::channel();
        let mut readers = vec![];
        readers.extend(child.stdout.take().map(|p| read_lines(p, to.clone())));
        readers.extend(child.stderr.take().map(|p| read_lines(p, to)));
        Ok(Process { child, lines, readers, code: None })
    }
}

impl Running for Process {
    fn lines(&mut self) -> Vec<String> {
        self.lines.try_iter().collect()
    }

    fn exit(&mut self) -> Option<i32> {
        if self.code.is_none() {
            let status = self.child.try_wait().ok()??;
            // дочитать вывод; трубу может держать оставшийся дочерний процесс, поэтому не дольше секунды
            let deadline = Instant::now() + Duration::from_secs(1);
            while self.readers.iter().any(|r| !r.is_finished()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            self.code = Some(status.code().unwrap_or(-1));
        }
        self.code
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if self.code.is_none() && matches!(self.child.try_wait(), Ok(None)) {
            platform::kill_tree(self.child.id());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn cmd(script: &str, input: &[u8]) -> Run {
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        Run {
            program: system.join("cmd.exe"),
            args: vec!["/d".into(), "/c".into(), script.into()],
            env: vec![("AIROUTE_TEST_VALUE", "42".into())],
            env_remove: vec!["PSModulePath"],
            input: input.to_vec(),
            dir: std::env::temp_dir(),
            elevated: false,
        }
    }

    fn finish(process: &mut dyn Running) -> (i32, Vec<String>) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut lines = vec![];
        loop {
            let code = process.exit();
            lines.extend(process.lines());
            if let Some(code) = code {
                return (code, lines);
            }
            assert!(Instant::now() < deadline, "программа не кончилась");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn output_input_environment_and_exit_code() {
        let mut p = ThisComputer.start(cmd("findstr x& echo %AIROUTE_TEST_VALUE%& echo bad 1>&2& exit 3", b"x from input\r\n")).unwrap();
        let (code, mut lines) = finish(p.as_mut());
        lines.sort();
        assert_eq!(code, 3);
        assert_eq!(lines, ["42", "bad", "x from input"]);
    }

    /// Отмена: бросили незаконченный процесс — завершается он и его дочерний.
    #[test]
    fn dropping_kills_the_whole_tree() {
        let dir = tempfile::tempdir().unwrap();
        let mark = dir.path().join("late");
        // дочерний cmd оставил бы файл через несколько секунд, если бы пережил отмену
        std::fs::write(dir.path().join("child.cmd"), "@ping -n 5 127.0.0.1 >nul\r\n@echo x> late\r\n").unwrap();
        let started = Instant::now();
        let process = ThisComputer.start(Run { dir: dir.path().to_path_buf(), ..cmd("cmd /d /c child.cmd", b"") }).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        drop(process);
        assert!(started.elapsed() < Duration::from_secs(4), "отмена не ждёт конца программы");
        std::thread::sleep(Duration::from_secs(5));
        assert!(!mark.exists());
    }
}
