#![cfg_attr(all(not(debug_assertions), not(feature = "console")), windows_subsystem = "windows")]

fn main() {
    airoute::install_crash_guard();
    if std::env::args().any(|a| a == "--uninstall") {
        return airoute::release_system();
    }
    airoute::run()
}
