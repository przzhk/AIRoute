//! Сторож AIRoute: отдельный маленький exe. Что он делает, описано в airoute_core::freeze.
//! Окна и консоли у него нет ни в какой сборке.
#![windows_subsystem = "windows"]

fn main() {
    #[cfg(any(windows, target_os = "macos"))]
    airoute_core::freeze::run_guard();
}
