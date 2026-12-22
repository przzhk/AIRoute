//! Всё, что зависит от Windows. На других системах — заглушки для проверки.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;

pub struct KnownApp {
    pub id: &'static str,
    pub name: &'static str,
    /// Имена процессов: первое основное, остальные для старых и переименованных версий.
    pub exes: &'static [&'static str],
    /// Так же называется программа для командной строки: отличаем по файлам рядом с exe.
    pub cli_namesake: bool,
    pub stub: &'static str,
    pub start_name: &'static str,
    /// Части имени пакета Microsoft Store, где лежит логотип (по порядку).
    pub appx: &'static [&'static str],
}

/// claude.exe — это и Claude, и Claude Code, их различает cli_namesake. Codex.exe — и старая программа Codex,
/// и Codex CLI: он по-прежнему считается запущенной программой ChatGPT, и «перезапустить» закрывает и его.
pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exes: &["claude.exe"], cli_namesake: true, stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_name: "Claude", appx: &["Claude"] },
    // С июля 2026 ChatGPT и Codex — одно приложение «ChatGPT» (пакет OpenAI.Codex, процесс ChatGPT.exe).
    // Старая отдельная версия называется «ChatGPT Classic» (пакет OpenAI.ChatGPT-Desktop).
    KnownApp { id: "chatgpt", name: "ChatGPT", exes: &["ChatGPT.exe", "ChatGPT Classic.exe", "Codex.exe"], cli_namesake: false, stub: "", start_name: "ChatGPT", appx: &["OpenAI.Codex", "OpenAI.ChatGPT"] },
    KnownApp { id: "antigravity", name: "Antigravity", exes: &["Antigravity.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_name: "Antigravity", appx: &["Antigravity"] },
    KnownApp { id: "cursor", name: "Cursor", exes: &["Cursor.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_name: "Cursor", appx: &["Cursor"] },
];

/// Переменные окружения пользователя как хранилище для учёта настроек.
pub struct EnvStore;

impl crate::owned::Store for EnvStore {
    fn ns(&self) -> String {
        "env".into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        get_user_env_opt(key)
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        set_user_env_opt(key, v)
    }
}
