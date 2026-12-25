#![cfg_attr(all(not(debug_assertions), not(feature = "console")), windows_subsystem = "windows")]

fn main() {
    airoute::install_crash_guard();
    airoute::forget_inherited_folders();
    // `--uninstall [файл]`: куда записать, что вернуть не удалось
    let mut args = std::env::args_os().skip_while(|a| a != "--uninstall");
    if args.next().is_some() {
        std::process::exit(airoute::release_system(args.next().map(Into::into)));
    }
    airoute::run()
}
