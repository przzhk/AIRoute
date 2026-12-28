//! Реализация для Windows: реестр, WinINet, DPAPI, процессы.

mod discover;
mod dpapi;
mod env;
mod freeze;
mod icon;
mod job;
mod launch;
mod pac;
mod process;
mod run_once;
mod setup;
mod signals;
mod util;
mod watch;

pub use discover::{installed_apps, machine_path, package_registered, process_images};
pub use dpapi::{try_protect, unprotect};
pub(crate) use env::{env_batch, flush_env_notify};
pub use freeze::{
    ask_first_at_shutdown, awake_ms, creation_time, hold, install_dirs, on_session, windows_dir, Held, Method, Refusal, Scanner, SessionEnd, Watched, GUARD_WINDOW,
};
pub use env::{expand_vars, get_user_env_opt, get_user_path, set_user_env_opt, set_user_path};
pub use icon::app_icon_png;
pub use job::end_with_us;
// имена, общие с macOS
pub use freeze::{windows_dir as system_dir, GUARD_WINDOW as GUARD_NAME};
pub use launch::{close_app, hide_console, launch_app, machine_env, open_path, restart_app};
pub use pac::{pac_active, pac_announced, pac_displaced, pac_leftover, pac_pick_up, set_system_pac, PacStore};
pub use process::{app_starts, process_starts, running_apps, wait_copies, wait_own_copies};
pub use run_once::keep_run_once;
pub use setup::{elevates_as_self, file_signer, free_space, kill_tree, run_elevated};
pub use signals::{ai_running, watch_signals};
pub use util::replace_file;
pub use watch::watch_proxy_settings;
