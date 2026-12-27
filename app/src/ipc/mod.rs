//! Связь с программой: команды (api), события (on) и окно с диалогами (host).

pub mod api;
pub mod host;
mod tauri;

pub use tauri::{listen, on};
