//! Подставные программы для проверок macOS (и ядра, и сторожа через `#[path]`): крошечный exe, который крутит
//! счётчик в файле. Копии лежат в своих временных папках `airoute-test-…` — только им разрешено слать сигналы.
//! Копия системной /bin/sleep не годится: вне своего места macOS её не запустит.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const BODY: &str = r#"
fn main() {
    use std::io::{Seek, Write};
    let Some(path) = std::env::var_os("AIROUTE_TEST_COUNTER") else { return };
    let mut file = std::fs::File::create(path).unwrap();
    // сама уходит через пару минут, если проверку убили и прибрать за ней некому
    for count in 1u64..24_000 {
        file.rewind().unwrap();
        file.write_all(&count.to_le_bytes()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
"#;

/// Собранная один раз за запуск проверок программа.
fn program() -> &'static Path {
    static PROGRAM: OnceLock<(tempfile::TempDir, PathBuf)> = OnceLock::new();
    let (_, path) = PROGRAM.get_or_init(|| {
        let dir = tempfile::Builder::new().prefix("airoute-test-build-").tempdir().unwrap();
        let (source, exe) = (dir.path().join("dummy.rs"), dir.path().join("dummy"));
        std::fs::write(&source, BODY).unwrap();
        let built = Command::new("rustc").args(["--edition", "2021", "-o"]).arg(&exe).arg(&source).status().unwrap();
        assert!(built.success(), "подставная программа не собралась");
        (dir, exe)
    });
    path
}

pub struct Folder {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Folder {
    pub fn new() -> Folder {
        let dir = tempfile::Builder::new().prefix("airoute-test-").tempdir().unwrap();
        // система называет процессы настоящими путями
        let path = std::fs::canonicalize(dir.path()).unwrap();
        Folder { _dir: dir, path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn command(&self, name: &str) -> (Command, PathBuf) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let exe = self.path.join(name);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        if !exe.is_file() {
            std::fs::copy(program(), &exe).unwrap();
        }
        let counter = self.path.join(format!("counter-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
        let mut command = Command::new(&exe);
        command.env("AIROUTE_TEST_COUNTER", &counter).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        (command, counter)
    }

    /// Копирует подставную программу под именем `name` (можно с подпапками), запускает и ждёт, пока она пойдёт.
    pub fn dummy(&self, name: &str) -> Dummy {
        let (mut command, counter) = self.command(name);
        Dummy::wait_start(command.spawn().unwrap(), counter, None)
    }

    /// Запуск без ожидания: программу могут заморозить раньше, чем она успеет начать.
    pub fn dummy_without_waiting(&self, name: &str) -> Dummy {
        let (mut command, counter) = self.command(name);
        Dummy { child: command.spawn().unwrap(), counter, terminal: None }
    }

    /// То же со своим псевдотерминалом, как у программы, запущенной в Terminal.
    pub fn dummy_in_terminal(&self, name: &str) -> Dummy {
        let (mut command, counter) = self.command(name);
        let (mut main, mut side) = (0, 0);
        // SAFETY: openpty заполняет оба номера; в дочернем процессе только setsid и ioctl
        unsafe {
            assert_eq!(libc::openpty(&mut main, &mut side, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()), 0);
            command.pre_exec(move || {
                if libc::setsid() < 0 || libc::ioctl(side, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command.spawn().unwrap();
        Dummy::wait_start(child, counter, Some([main, side]))
    }
}

pub struct Dummy {
    child: Child,
    counter: PathBuf,
    terminal: Option<[i32; 2]>,
}

impl Dummy {
    fn wait_start(child: Child, counter: PathBuf, terminal: Option<[i32; 2]>) -> Dummy {
        let dummy = Dummy { child, counter, terminal };
        let started = Instant::now();
        while dummy.count().is_none() {
            assert!(started.elapsed() < Duration::from_secs(30), "подставная программа не запустилась");
            std::thread::sleep(Duration::from_millis(5));
        }
        dummy
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn created(&self) -> i64 {
        crate::freeze::macos::creation_time(self.pid()).unwrap()
    }

    fn count(&self) -> Option<u64> {
        Some(u64::from_le_bytes(std::fs::read(&self.counter).ok()?.try_into().ok()?))
    }

    /// Идёт ли программа сейчас: сдвинулся ли счётчик. Замороженную ждём 150 мс.
    pub fn runs(&self) -> bool {
        let before = self.count();
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(5));
            if self.count().is_some_and(|now| Some(now) != before) {
                return true;
            }
        }
        false
    }

    pub fn ends_within(&mut self, wait: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < wait {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

impl Drop for Dummy {
    fn drop(&mut self) {
        // SIGKILL завершает и остановленную
        let _ = self.child.kill();
        let _ = self.child.wait();
        for fd in self.terminal.into_iter().flatten() {
            // SAFETY: номера свои
            unsafe { libc::close(fd) };
        }
    }
}
