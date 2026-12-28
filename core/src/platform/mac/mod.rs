//! Реализация для macOS. Пока только сигнатуры: тела помечены номером рабочего пакета.
//! Проверки сюда не попадают — они собираются с `fake-system` (см. `platform.rs`).

// снять, когда тела будут написаны
#![allow(unused_variables, dead_code)]

mod clock;
mod discover;
mod env;
mod freeze;
mod fs;
mod icon;
mod job;
mod launch;
mod pac;
mod process;
mod run_once;
mod secrets;
mod setup;
mod signals;
mod watch;

pub use clock::awake_ms;
pub use discover::{install_dirs, installed_apps, package_registered, process_images};
pub(crate) use env::{env_batch, flush_env_notify};
pub use env::{expand_vars, get_user_env_opt, get_user_path, machine_env, machine_path, set_user_env_opt, set_user_path};
pub use freeze::{ask_first_at_shutdown, creation_time, hold, on_session, system_dir, Held, Method, Refusal, Scanner, SessionEnd, Watched, GUARD_NAME};
pub use fs::{free_space, replace_file};
pub use icon::app_icon_png;
pub use job::end_with_us;
pub use launch::{close_app, hide_console, launch_app, open_path, restart_app};
pub use pac::{pac_active, pac_announced, pac_displaced, pac_leftover, pac_overridden, pac_pick_up, set_system_pac, PacStore};
pub use process::{ai_running, app_starts, process_starts, running_apps, wait_copies, wait_own_copies};
pub use run_once::keep_run_once;
pub use secrets::{try_protect, unprotect};
pub use setup::{elevates_as_self, file_signer, kill_tree, run_elevated};
pub use signals::watch_signals;
pub use watch::watch_proxy_settings;
