//! Реализация для Windows: реестр, WinINet, DPAPI, процессы.

mod discover;
mod dpapi;
mod env;
mod icon;
mod launch;
mod pac;
mod process;
mod session;
mod setup;
mod signals;
mod util;

pub use discover::{installed_apps, machine_path, process_images};
pub use dpapi::{try_protect, unprotect};
pub(crate) use env::{env_batch, flush_env_notify};
pub use env::{expand_vars, get_user_env_opt, get_user_path, set_user_env_opt, set_user_path};
pub use icon::app_icon_png;
pub use launch::{close_app, hide_console, launch_app, open_path, restart_app};
pub use pac::{pac_active, set_system_pac, PacStore};
pub use process::{running_apps, wait_own_copies};
pub use session::on_session_end;
pub use setup::{file_signer, free_space, kill_tree};
pub use signals::{ai_running, watch_signals};
pub use util::replace_file;
