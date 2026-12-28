//! Всё, что зависит от системы: Windows, macOS и подмена в памяти для проверок (`fake-system`, прочие системы).

use airoute_contract::AppId;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(all(target_os = "macos", not(feature = "fake-system")))]
mod mac;
#[cfg(all(target_os = "macos", not(feature = "fake-system")))]
pub use mac::*;

#[cfg(not(any(windows, all(target_os = "macos", not(feature = "fake-system")))))]
mod stub;
#[cfg(not(any(windows, all(target_os = "macos", not(feature = "fake-system")))))]
pub use stub::*;

// Программы и процессы macOS проверяются и при подмене: только чтение, временные пакеты и свои подставные
// процессы. Остального (прокси, окружения, Связки ключей) здесь нет.
#[cfg(all(test, target_os = "macos", feature = "fake-system"))]
#[path = "platform/mac"]
#[allow(dead_code)]
mod mac_checked {
    pub mod discover;
    pub mod icon;
    pub mod job;
    pub mod launch;
    pub mod process;
    pub mod setup;
}

// Проверки не должны доставать до настоящей системы: прокси, окружения, Связки ключей, домашней папки.
#[cfg(all(test, target_os = "macos", not(feature = "fake-system")))]
compile_error!("проверки на macOS собираются только с fake-system (его включает dev-зависимость в Cargo.toml)");

/// Метка зашифрованной записи. Одна на все системы: для macOS это непрозрачный признак, не только DPAPI.
pub const PROTECTED_PREFIX: &str = "dpapi:";

/// Зашифрована ли запись (`try_protect`).
pub fn is_protected(s: &str) -> bool {
    s.starts_with(PROTECTED_PREFIX)
}

/// 1970-01-01 в единицах FILETIME (100 нс с 1601 года).
pub const FILETIME_UNIX_EPOCH: i64 = 116_444_736_000_000_000;

/// Время запуска процесса во всех системах отдаётся как FILETIME: так его сравнивает `tools::stale`.
pub const fn filetime(unix_secs: i64, micros: i64) -> i64 {
    FILETIME_UNIX_EPOCH + unix_secs * 10_000_000 + micros * 10
}

/// Извещения системы, от которых зависит связь.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    /// Сменились адреса или пути в сеть. `up` — есть ли путь наружу вообще.
    Network { up: bool },
    Suspend,
    Resume,
}

pub struct KnownApp {
    pub id: &'static str,
    pub name: &'static str,
    /// Имена процессов: первое основное, остальные для старых и переименованных версий.
    pub exes: &'static [&'static str],
    /// Так же называется программа для командной строки: отличаем по файлам рядом с exe.
    pub cli_namesake: bool,
    pub stub: &'static str,
    /// Начала имени в меню «Пуск» и в «Программы и компоненты»: сначала нынешнее, потом прежние.
    pub start_names: &'static [&'static str],
    /// Части имени пакета Microsoft Store, где лежит логотип (по порядку).
    pub appx: &'static [&'static str],
    /// Идентификаторы пакета macOS: сначала нынешний.
    pub bundle_ids: &'static [&'static str],
}

impl KnownApp {
    /// Та же программа в договоре с окном.
    pub fn app_id(&self) -> AppId {
        self.id.parse().expect("каждая программа из APPS есть в договоре")
    }
}

/// Из bundle_ids на живом Mac проверены только первые у Claude и ChatGPT, остальные — по памяти.
/// claude.exe — это и Claude, и Claude Code, а Codex.exe — и старая программа Codex, и Codex CLI: их различает cli_namesake.
pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exes: &["claude.exe"], cli_namesake: true, stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_names: &["Claude"], appx: &["Claude"], bundle_ids: &["com.anthropic.claudefordesktop"] },
    // С июля 2026 ChatGPT и Codex — одно приложение «ChatGPT» (пакет OpenAI.Codex, процесс ChatGPT.exe).
    // Старая отдельная версия называется «ChatGPT Classic» (пакет OpenAI.ChatGPT-Desktop).
    KnownApp { id: "chatgpt", name: "ChatGPT", exes: &["ChatGPT.exe", "ChatGPT Classic.exe", "Codex.exe"], cli_namesake: true, stub: "", start_names: &["ChatGPT"], appx: &["OpenAI.Codex", "OpenAI.ChatGPT"], bundle_ids: &["com.openai.codex", "com.openai.chat"] },
    // редактор Antigravity IDE ставится в свою папку со своим exe, переключатель у них общий
    KnownApp { id: "antigravity", name: "Antigravity", exes: &["Antigravity.exe", "Antigravity IDE.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_names: &["Antigravity"], appx: &["Antigravity"], bundle_ids: &["com.google.antigravity"] },
    // Cursor с 30.11.2026 называется Grok Build. На диске всё по-старому (Cursor.exe, папка, запись об установке),
    // новое имя только в «Пуске». Пакета в Store у него нет.
    KnownApp { id: "cursor", name: "Grok Build", exes: &["Cursor.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_names: &["Grok Build", "Cursor"], appx: &[], bundle_ids: &["com.todesktop.230313mzl4w4u92"] },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_app_is_in_the_contract() {
        for app in APPS {
            assert_eq!(app.app_id().as_str(), app.id);
            assert!(!app.bundle_ids.is_empty());
        }
    }

    #[test]
    fn protected_prefix_and_filetime() {
        assert!(is_protected("dpapi:AAAA"));
        assert!(!is_protected("secret"));
        assert_eq!(filetime(0, 0), FILETIME_UNIX_EPOCH);
        assert_eq!(filetime(1, 1), FILETIME_UNIX_EPOCH + 10_000_010);
    }
}
