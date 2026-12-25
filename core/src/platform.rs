//! Всё, что зависит от Windows. На других системах — заглушки для проверки.

use airoute_contract::AppId;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod stub;
#[cfg(not(windows))]
pub use stub::*;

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
}

impl KnownApp {
    /// Та же программа в договоре с окном.
    pub fn app_id(&self) -> AppId {
        self.id.parse().expect("каждая программа из APPS есть в договоре")
    }
}

/// claude.exe — это и Claude, и Claude Code, а Codex.exe — и старая программа Codex, и Codex CLI: их различает cli_namesake.
pub const APPS: &[KnownApp] = &[
    KnownApp { id: "claude", name: "Claude", exes: &["claude.exe"], cli_namesake: true, stub: r"%LOCALAPPDATA%\AnthropicClaude\claude.exe", start_names: &["Claude"], appx: &["Claude"] },
    // С июля 2026 ChatGPT и Codex — одно приложение «ChatGPT» (пакет OpenAI.Codex, процесс ChatGPT.exe).
    // Старая отдельная версия называется «ChatGPT Classic» (пакет OpenAI.ChatGPT-Desktop).
    KnownApp { id: "chatgpt", name: "ChatGPT", exes: &["ChatGPT.exe", "ChatGPT Classic.exe", "Codex.exe"], cli_namesake: true, stub: "", start_names: &["ChatGPT"], appx: &["OpenAI.Codex", "OpenAI.ChatGPT"] },
    // редактор Antigravity IDE ставится в свою папку со своим exe, переключатель у них общий
    KnownApp { id: "antigravity", name: "Antigravity", exes: &["Antigravity.exe", "Antigravity IDE.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\Antigravity\Antigravity.exe", start_names: &["Antigravity"], appx: &["Antigravity"] },
    // Cursor с 30.11.2026 называется Grok Build. На диске всё по-старому (Cursor.exe, папка, запись об установке),
    // новое имя только в «Пуске». Пакета в Store у него нет.
    KnownApp { id: "cursor", name: "Grok Build", exes: &["Cursor.exe"], cli_namesake: false, stub: r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe", start_names: &["Grok Build", "Cursor"], appx: &[] },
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
        }
    }
}
