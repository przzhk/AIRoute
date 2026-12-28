//! Часы без учёта сна (WP1).

/// Миллисекунды без сна: `Instant` на macOS — это CLOCK_UPTIME_RAW.
pub fn awake_ms() -> u64 {
    static BORN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    BORN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}
