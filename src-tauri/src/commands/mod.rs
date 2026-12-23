//! Команды, которые вызывает окно (app/src/ipc/api.ts). Те, что меняют настройки, идут через поток настроек.

pub(crate) mod apps;
pub(crate) mod diag;
pub(crate) mod link;
pub(crate) mod proxies;
pub(crate) mod settings;
pub(crate) mod tools;
