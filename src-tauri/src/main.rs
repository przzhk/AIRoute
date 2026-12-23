#![cfg_attr(all(not(debug_assertions), not(feature = "console")), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|a| a == "--pac-guard") {
        return airoute::run_pac_guard();
    }
    airoute::install_crash_guard();
    if std::env::args().any(|a| a == "--uninstall") {
        return airoute::release_system();
    }
    airoute::run()
}
