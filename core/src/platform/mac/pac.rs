//! Системный PAC через networksetup и SCDynamicStore (WP1).

/// Учёт настроек прокси. Пространство "macos", ключи `pac:<сетевая служба>`, значение — канонический JSON
/// `{"enabled":bool,"url":string}`. Выключенная служба с нашим адресом читается как пустое значение:
/// вернуть адрес к «(null)» networksetup не умеет.
pub struct PacStore;

impl crate::owned::Store for PacStore {
    fn ns(&self) -> String {
        "macos".into()
    }
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        todo!("WP1")
    }
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        todo!("WP1")
    }
}

pub fn set_system_pac(on: bool, port: u16, body: &str) -> Result<(), String> {
    todo!("WP1")
}
pub fn pac_pick_up(port: u16) -> Result<bool, String> {
    todo!("WP1")
}
pub fn pac_active(port: u16) -> bool {
    todo!("WP1")
}
pub fn pac_announced(port: u16) -> bool {
    todo!("WP1")
}
pub fn pac_leftover(port: u16) -> bool {
    todo!("WP1")
}
pub fn pac_displaced() -> bool {
    todo!("WP1")
}
