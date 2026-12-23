//! Подставные программы для проверок заморозки: крошечная программа, которая увеличивает счётчик в файле.
//! Живут только в своей временной папке `airoute-test-…`; настоящие программы проверки не трогают.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const COUNTER: &str = "AIROUTE_TEST_COUNTER";

/// Тело подставной программы. Сама завершается через минуту, если проверка упала и не убрала за собой.
const SOURCE: &str = r#"
use std::io::{Seek, Write};
fn main() {
    let Some(path) = std::env::var_os("AIROUTE_TEST_COUNTER") else { return };
    let mut file = std::fs::File::create(path).unwrap();
    for n in 1u64..12_000 {
        file.seek(std::io::SeekFrom::Start(0)).unwrap();
        file.write_all(&n.to_le_bytes()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
"#;

/// Собирается один раз и остаётся во временной папке: тестовый exe для этого слишком велик (сотня мегабайт).
fn program() -> &'static Path {
    static PROGRAM: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PROGRAM.get_or_init(|| {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        SOURCE.hash(&mut hash);
        let ready = std::env::temp_dir().join(format!("airoute-test-dummy-{:016x}.exe", hash.finish()));
        if !ready.is_file() {
            let build = Folder::new();
            let (source, exe) = (build.path().join("dummy.rs"), build.path().join("dummy.exe"));
            std::fs::write(&source, SOURCE).unwrap();
            let done = Command::new("rustc").args(["--edition", "2021", "-C", "strip=symbols", "-C", "opt-level=s", "-o"]).arg(&exe).arg(&source).status().unwrap();
            assert!(done.success(), "подставная программа не собралась");
            // другой процесс проверок мог успеть раньше
            let _ = std::fs::rename(&exe, &ready);
        }
        ready
    })
}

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

    /// Копирует подставную программу под именем `name` (можно с подпапками), запускает её и ждёт, пока она пойдёт.
    pub fn dummy(&self, name: &str) -> Dummy {
        let dummy = self.dummy_without_waiting(name);
        let started = Instant::now();
        while dummy.count().is_none() {
            assert!(started.elapsed() < Duration::from_secs(30), "подставная программа не запустилась");
            std::thread::sleep(Duration::from_millis(5));
        }
        dummy
    }

    /// То же без ожидания: программу могут заморозить раньше, чем она успеет начать.
    pub fn dummy_without_waiting(&self, name: &str) -> Dummy {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let exe = self.path().join(name);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        // именно копия: у жёсткой ссылки Windows может назвать путь запущенного по другой ссылке на тот же файл
        if !exe.is_file() {
            std::fs::copy(program(), &exe).unwrap();
        }
        let counter = self.path().join(format!("counter-{}", NEXT.fetch_add(1, Ordering::SeqCst)));
        let child = Command::new(&exe)
            .arg("dummy_body")
            .env(COUNTER, &counter)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Dummy { child, counter }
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
        // чтение может попасть на середину записи и не дать числа: это ещё не «идёт»
        let read = || (0..100).find_map(|_| self.count().or_else(|| {
            std::thread::sleep(Duration::from_millis(2));
            None
        }));
        let before = read();
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(150) {
            std::thread::sleep(Duration::from_millis(5));
            if self.count().is_some_and(|now| Some(now) != before) {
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
