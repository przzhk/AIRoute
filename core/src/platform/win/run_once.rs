//! Запись RunOnce: пока настройки Windows и программ применены, а автозапуска нет, после сбоя питания или синего экрана
//! вернуть их некому — Windows один раз запустит AIRoute после входа.

use std::path::Path;
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const NAME: &str = "AIRoute";

/// Значение AIRoute в RunOnce: настоящее — в реестре, в проверках — подставное.
trait Entry {
    fn write(&mut self, command: &str) -> std::io::Result<()>;
    fn remove(&mut self) -> std::io::Result<()>;
}

struct Registry;

impl Entry for Registry {
    fn write(&mut self, command: &str) -> std::io::Result<()> {
        RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?.0.set_value(NAME, &command)
    }

    fn remove(&mut self) -> std::io::Result<()> {
        let removed = RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?.0.delete_value(NAME);
        removed.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    }
}

/// `needed` — настройки применены, а сама AIRoute после перезагрузки не запустится.
pub fn keep_run_once(needed: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    keep(&mut Registry, needed, &exe).map_err(|e| e.to_string())
}

fn keep(entry: &mut impl Entry, needed: bool, exe: &Path) -> std::io::Result<()> {
    if needed {
        entry.write(&format!("\"{}\" --hidden", exe.display()))
    } else {
        entry.remove()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Option<String>);

    impl Entry for Fake {
        fn write(&mut self, command: &str) -> std::io::Result<()> {
            self.0 = Some(command.into());
            Ok(())
        }
        fn remove(&mut self) -> std::io::Result<()> {
            self.0 = None;
            Ok(())
        }
    }

    #[test]
    fn the_entry_lives_only_while_it_is_needed() {
        let mut entry = Fake::default();
        keep(&mut entry, true, Path::new(r"C:\Program Files\AIRoute\airoute.exe")).unwrap();
        assert_eq!(entry.0.as_deref(), Some(r#""C:\Program Files\AIRoute\airoute.exe" --hidden"#));
        keep(&mut entry, false, Path::new("airoute.exe")).unwrap();
        assert_eq!(entry.0, None);
    }
}
