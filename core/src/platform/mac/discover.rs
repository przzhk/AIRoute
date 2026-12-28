//! Установленные программы (WP3), по `KnownApp::bundle_ids`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDictionary, NSString};

use crate::platform::{KnownApp, APPS};

/// Значение строки из Info.plist (XML или двоичного). Больше в пакете ничего не читается.
pub(super) fn plist_string(bundle: &Path, key: &str) -> Option<String> {
    autoreleasepool(|_| {
        let file = NSString::from_str(bundle.join("Contents/Info.plist").to_str()?);
        #[allow(deprecated)]
        let dict: Retained<NSDictionary<NSString, AnyObject>> = unsafe { NSDictionary::dictionaryWithContentsOfFile(&file) }?;
        let value = dict.objectForKey(&NSString::from_str(key))?;
        Some(value.downcast::<NSString>().ok()?.to_string())
    })
}

/// Пакеты `.app` прямо в этих папках с одним из идентификаторов; сначала по порядку идентификаторов.
fn bundles_in(dirs: &[PathBuf], ids: &[&str]) -> Vec<PathBuf> {
    let mut found: Vec<(usize, PathBuf)> = dirs
        .iter()
        .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .filter_map(|p| {
            let id = plist_string(&p, "CFBundleIdentifier")?;
            Some((ids.iter().position(|w| w.eq_ignore_ascii_case(&id))?, p))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

/// Где пакет, по мнению LaunchServices: программу могли положить не в «Программы».
fn registered(id: &str) -> Option<PathBuf> {
    autoreleasepool(|_| {
        let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
        let path = PathBuf::from(url.path()?.to_string());
        // корзину и образы диска за установленное не считаем
        let text = path.to_string_lossy();
        (path.is_dir() && !text.contains("/.Trash/") && !text.starts_with("/Volumes/")).then_some(path)
    })
}

fn find(app: &KnownApp) -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    dirs.extend(std::env::var_os("HOME").map(|h| Path::new(&h).join("Applications")));
    let mut found = bundles_in(&dirs, app.bundle_ids);
    for path in app.bundle_ids.iter().filter_map(|id| registered(id)) {
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

/// Опрашивается каждые несколько секунд, поэтому ищем заново не чаще.
const AGE: Duration = Duration::from_secs(10);
type Cache = HashMap<&'static str, (Instant, Vec<PathBuf>)>;

/// Папки установленной программы с окном; нужны правилам заморозки (WP4).
pub fn install_dirs(app: &KnownApp) -> Vec<PathBuf> {
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let mut cache = crate::lock(&CACHE);
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some((at, found)) = cache.get(app.id) {
        if at.elapsed() < AGE && found.iter().all(|p| p.is_dir()) {
            return found.clone();
        }
    }
    let found = find(app);
    cache.insert(app.id, (Instant::now(), found.clone()));
    found
}

pub fn installed_apps() -> HashMap<String, bool> {
    APPS.iter().map(|a| (a.id.to_string(), !install_dirs(a).is_empty())).collect()
}

pub fn package_registered(id: &str) -> bool {
    APPS.iter().find(|a| a.id == id).is_some_and(|a| !install_dirs(a).is_empty())
}

/// Полные пути программ своего пользователя, чьё имя файла подходит.
pub fn process_images(wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let me = crate::freeze::macos::uid();
    let table = crate::freeze::macos::table();
    table.into_iter().filter(|p| p.uid == me && Path::new(&p.image).file_name().is_some_and(|n| wanted(&n.to_string_lossy()))).map(|p| p.image).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle(dir: &Path, name: &str, id: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::create_dir_all(path.join("Contents")).unwrap();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleExecutable</key><string>Main</string></dict></plist>"
        );
        std::fs::write(path.join("Contents/Info.plist"), plist).unwrap();
        path
    }

    #[test]
    fn bundles_are_told_by_identifier_not_by_name() {
        let d = tempfile::tempdir().unwrap();
        let classic = bundle(d.path(), "Old.app", "com.example.classic");
        let current = bundle(d.path(), "Zed.app", "com.example.current");
        bundle(d.path(), "Current.app", "com.example.other");
        std::fs::create_dir_all(d.path().join("Broken.app")).unwrap();
        let found = bundles_in(&[d.path().into(), d.path().join("missing")], &["com.example.current", "com.example.classic"]);
        assert_eq!(found, [current.clone(), classic], "нынешний идентификатор первым");
        assert_eq!(plist_string(&current, "CFBundleExecutable").as_deref(), Some("Main"));
        assert_eq!(plist_string(&current, "Missing"), None);
    }
}
