//! Подставные программы для проверок заморозки: копия самого тестового exe, которая увеличивает счётчик в файле.
//! Живут только в своей временной папке `airoute-test-…`; настоящие программы проверки не трогают.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const COUNTER: &str = "AIROUTE_TEST_COUNTER";

pub struct Folder(pub tempfile::TempDir);

impl Folder {
    pub fn new() -> Folder {
        Folder::named("airoute-test-")
    }

    pub fn named(prefix: &str) -> Folder {
        Folder(tempfile::Builder::new().prefix(prefix).tempdir().unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    /// Копирует тестовый exe под именем `name` (можно с подпапками) и запускает его подставной программой.
    pub fn dummy(&self, name: &str) -> Dummy {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let exe = self.path().join(name);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        if !exe.is_file() {
            let me = std::env::current_exe().unwrap();
            // ссылка вместо копии, если временная папка на том же диске: быстрее
            std::fs::hard_link(&me, &exe).or_else(|_| std::fs::copy(&me, &exe).map(|_| ())).unwrap();
        }
        let counter = self.path().join(format!("counter-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
        let child = Command::new(&exe)
            .args(["--exact", "freeze::testing::dummy_body", "--ignored", "--nocapture", "--test-threads=1"])
            .env(COUNTER, &counter)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let dummy = Dummy { child, counter };
        let started = Instant::now();
        while dummy.count().is_none() {
            assert!(started.elapsed() < Duration::from_secs(20), "подставная программа не запустилась");
            std::thread::sleep(Duration::from_millis(5));
        }
        dummy
    }
}

pub struct Dummy {
    child: Child,
    counter: PathBuf,
}

impl Dummy {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn created(&self) -> i64 {
        use std::os::windows::io::AsRawHandle;
        crate::platform::creation_time(windows::Win32::Foundation::HANDLE(self.child.as_raw_handle())).unwrap()
    }

    fn count(&self) -> Option<u64> {
        let bytes = std::fs::read(&self.counter).ok()?;
        Some(u64::from_le_bytes(bytes.try_into().ok()?))
    }

    /// Идёт ли программа сейчас: сдвинулся ли счётчик. Замороженную ждём 150 мс.
    pub fn runs(&self) -> bool {
        let before = self.count();
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(5));
            let now = self.count();
            if now.is_some() && now != before {
                return true;
            }
        }
        false
    }

    pub fn kill_without_waiting(&mut self) {
        let _ = self.child.kill();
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
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Тело подставной программы; без переменной окружения ничего не делает.
#[test]
#[ignore = "не проверка: так работает подставная программа"]
fn dummy_body() {
    use std::io::{Seek, Write};
    let Some(path) = std::env::var_os(COUNTER) else { return };
    let mut file = std::fs::File::create(path).unwrap();
    // сам завершается, если тест упал и не убрал за собой
    for n in 1u64..12_000 {
        file.seek(std::io::SeekFrom::Start(0)).unwrap();
        file.write_all(&n.to_le_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}
