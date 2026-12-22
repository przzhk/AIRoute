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
    pub stub: &'static str,
    pub start_name: &'static str,
    /// Части имени пакета Microsoft Store, где лежит логотип (по порядку).
    pub appx: &'static [&'static str],
}

/// Имена процессов общие с одноимёнными CLI: claude.exe — это и Claude Code, Codex.exe — и Codex CLI.
/// Поэтому открытый в терминале CLI считается запущенной программой, а «перезапустить» закрывает и его. Так было всегда.
pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exes: &["claude.exe"], stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_name: "Claude", appx: &["Claude"] },
    // С июля 2026 ChatGPT и Codex — одно приложение «ChatGPT» (пакет OpenAI.Codex, процесс ChatGPT.exe).
    // Старая отдельная версия называется «ChatGPT Classic» (пакет OpenAI.ChatGPT-Desktop).
    KnownApp { id: "chatgpt", name: "ChatGPT", exes: &["ChatGPT.exe", "ChatGPT Classic.exe", "Codex.exe"], stub: "", start_name: "ChatGPT", appx: &["OpenAI.Codex", "OpenAI.ChatGPT"] },
    KnownApp { id: "antigravity", name: "Antigravity", exes: &["Antigravity.exe"], stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_name: "Antigravity", appx: &["Antigravity"] },
    KnownApp { id: "cursor", name: "Cursor", exes: &["Cursor.exe"], stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_name: "Cursor", appx: &["Cursor"] },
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
