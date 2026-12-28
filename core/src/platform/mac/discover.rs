//! Установленные программы (WP3), по `KnownApp::bundle_ids`.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::platform::KnownApp;

pub fn installed_apps() -> HashMap<String, bool> {
    todo!("WP3")
}
pub fn package_registered(id: &str) -> bool {
    todo!("WP3")
}
pub fn process_images(wanted: impl Fn(&str) -> bool) -> Vec<String> {
    todo!("WP3")
}
/// Папки установленной программы с окном; нужны правилам заморозки (WP4).
pub fn install_dirs(app: &KnownApp) -> Vec<PathBuf> {
    todo!("WP3")
}
