pub mod apply;
pub mod check;
pub mod config;
pub mod dotenv;
pub mod freeze;
pub mod hosts;
mod hysteria;
pub mod integrations;
mod jsonc;
pub mod link;
pub mod owned;
pub mod platform;
pub mod proxy;
pub mod relay;
pub mod reputation;
pub mod route;
pub mod server;
pub mod singbox;
pub mod stats;
pub mod tools;
pub mod vless;

/// Замок, который переживает панику в другом потоке: одна ошибка не должна ломать все следующие обращения.
pub fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
