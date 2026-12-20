#![cfg_attr(all(not(debug_assertions), not(feature = "console")), windows_subsystem = "windows")]

fn main() {
    airoute::install_crash_guard();
    airoute::run()
}
