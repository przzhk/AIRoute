//! Что установлено на компьютере: exe в известных местах, записи об установке, пакеты Microsoft Store.

use super::super::{KnownApp, APPS};
use super::env::expand_vars;
use super::process::{image_path, is_desktop, Snapshot};
use super::util::on_com_thread;
use std::cell::LazyCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

/// Запись «Программы и компоненты».
pub(super) struct UninstallEntry {
    display_name: String,
    display_icon: Option<String>,
    install_location: Option<String>,
}

/// Записи об установке: реестр читается один раз на операцию и только если до них дошло.
pub(super) type Entries = LazyCell<Vec<UninstallEntry>>;

pub(super) fn entries() -> Entries {
    LazyCell::new(uninstall_entries)
}

fn name_starts(name: &str, start_names: &[&str]) -> bool {
    let name = name.to_lowercase();
    // «Grok Build CLI» — запись winget о программе для терминала, а не о редакторе
    !name.ends_with(" cli") && start_names.iter().any(|s| name.starts_with(&s.to_lowercase()))
}

/// Только записи известных программ: остальные не нужны.
fn uninstall_entries() -> Vec<UninstallEntry> {
    let mut out = vec![];
    for (root, path) in [
        (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(k) = RegKey::predef(root).open_subkey(path) else { continue };
        for name in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey(&name) else { continue };
            let display_name: String = sk.get_value("DisplayName").unwrap_or_default();
            if APPS.iter().any(|a| name_starts(&display_name, a.start_names)) {
                let display_icon = sk.get_value("DisplayIcon").ok();
                out.push(UninstallEntry { display_name, display_icon, install_location: sk.get_value("InstallLocation").ok() });
            }
        }
    }
    out
}

/// Где искать exe программы, по порядку: запущенный процесс, известные папки, записи об установке.
/// Лениво: пока подходит раннее место, поздние не читаются.
pub(super) fn candidates<'a>(
    app: &'a KnownApp,
    running: impl Iterator<Item = String> + 'a,
    local: &str,
    entries: &'a LazyCell<Vec<UninstallEntry>, impl FnOnce() -> Vec<UninstallEntry>>,
) -> impl Iterator<Item = String> + 'a {
    let exe = app.exes[0];
    let stem = exe.trim_end_matches(".exe");
    let stub = (!app.stub.is_empty()).then(|| expand_vars(app.stub));
    let known = [format!(r"{local}\Programs\{stem}"), format!(r"{local}\Programs\{}", stem.to_lowercase()), format!(r"{local}\{stem}"), format!(r"C:\Program Files\{stem}")]
        .map(|dir| format!(r"{dir}\{exe}"));
    let registered = std::iter::once(entries)
        .flat_map(|e| e.iter())
        .filter(|e| name_starts(&e.display_name, app.start_names))
        .flat_map(move |e| {
            // пустой InstallLocation дал бы путь от корня текущего диска
            let folder = e.install_location.as_deref().map(|l| l.trim_end_matches('\\')).filter(|l| !l.is_empty());
            e.display_icon.clone().into_iter().chain(folder.map(|l| format!(r"{l}\{exe}")))
        });
    running.chain(stub).chain(known).chain(registered)
}

pub(super) fn local_app_data() -> String {
    std::env::var("LOCALAPPDATA").unwrap_or_default()
}

/// «путь» или «путь,номер значка», возможно в кавычках.
pub(super) fn split_icon_spec(raw: &str) -> (&str, i32) {
    let (path, index) = raw.rsplit_once(',').and_then(|(path, i)| Some((path, i.trim().parse().ok()?))).unwrap_or((raw, 0));
    (path.trim().trim_matches('"'), index)
}

/// Существующий exe именно этой программы из строки кандидата. Файлы из WindowsApps не подходят: их нельзя
/// запустить напрямую. Остальное отсекает имя: запись winget «Claude Code» начинается так же, как «Claude».
pub(super) fn launchable(app: &KnownApp, raw: &str) -> Option<PathBuf> {
    let p = expand_vars(split_icon_spec(raw).0);
    let path = Path::new(&p);
    let named = path.file_name().is_some_and(|n| app.exes.iter().any(|x| n.to_string_lossy().eq_ignore_ascii_case(x)));
    // у тёзки программы для терминала рядом лежат файлы окна; заглушка установщика держит их в папке версии
    let window = || !app.cli_namesake || is_desktop(&p) || p.eq_ignore_ascii_case(&expand_vars(app.stub));
    (named && !p.to_lowercase().contains("\\windowsapps\\") && path.is_file() && window()).then(|| p.into())
}

// ---------- Microsoft Store ----------

/// Пакеты Store текущего пользователя без служебных библиотек. Вызывать в потоке с COM.
fn store_packages() -> windows::core::Result<Vec<(String, Package)>> {
    let all = PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())?;
    let named = |p: Package| -> windows::core::Result<Option<(String, Package)>> {
        Ok(if p.IsFramework()? { None } else { Some((p.Id()?.Name()?.to_string(), p)) })
    };
    Ok(all.into_iter().filter_map(|p| named(p).ok().flatten()).collect())
}

fn name_contains(name: &str, part: &str) -> bool {
    name.to_lowercase().contains(&part.to_lowercase())
}

/// Пакет с логотипом: из подходящих по части имени — с самым коротким именем, из равных — первый по алфавиту.
fn shortest_match<'a>(names: impl Iterator<Item = &'a str>, part: &str) -> Option<usize> {
    let matching = names.enumerate().filter(|(_, n)| name_contains(n, part));
    matching.min_by_key(|(_, n)| (n.len(), n.to_lowercase())).map(|(i, _)| i)
}

fn package_dir(p: &Package) -> windows::core::Result<HSTRING> {
    p.InstalledPath().or_else(|_| p.InstalledLocation()?.Path())
}

/// Папки пакетов Store с логотипом программы, в порядке её частей имени. Пусто, если Windows не ответила.
pub(super) fn store_logo_dirs(app: &KnownApp) -> Vec<PathBuf> {
    let found = on_com_thread(|| {
        let packages = store_packages().unwrap_or_default();
        let dir_of = |part: &&str| {
            let i = shortest_match(packages.iter().map(|(n, _)| n.as_str()), part)?;
            let dir = package_dir(&packages[i].1).ok()?.to_string();
            (!dir.is_empty()).then(|| PathBuf::from(dir))
        };
        app.appx.iter().filter_map(dir_of).collect()
    });
    found.unwrap_or_default()
}

fn store_names() -> Vec<String> {
    on_com_thread(|| store_packages().unwrap_or_default().into_iter().map(|(n, _)| n).collect()).unwrap_or_default()
}

fn in_store(names: &[String], app: &KnownApp) -> bool {
    app.appx.iter().any(|part| names.iter().any(|n| name_contains(n, part)))
}

/// Стоит ли программа из Store — по списку пакетов пользователя в реестре. Это одно чтение ключа без обхода самих
/// пакетов, поэтому годится для опроса раз в несколько секунд.
pub fn package_registered(id: &str) -> bool {
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(PACKAGES) else { return false };
    let names: Vec<String> = key.enum_keys().flatten().collect();
    APPS.iter().any(|a| a.id == id && in_store(&names, a))
}

/// PATH всего компьютера: установщики «для всех» пишут туда.
pub fn machine_path() -> String {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    key.and_then(|k| k.get_value("Path")).unwrap_or_default()
}

/// Полные пути запущенных программ, чьё имя файла подходит под `wanted`. Пути, которые Windows не отдаёт, пропущены.
pub fn process_images(wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let snapshot = Snapshot::take();
    snapshot.pids(wanted).into_iter().map(image_path).filter(|p| !p.is_empty()).collect()
}

/// Какие программы есть на компьютере. Ярлыкам в «Пуске» не верим: они остаются и после удаления.
pub fn installed_apps() -> HashMap<String, bool> {
    let snapshot = Snapshot::take();
    let entries = entries();
    let store = LazyCell::new(store_names);
    let local = local_app_data();
    APPS.iter()
        .map(|a| {
            let on_disk = || candidates(a, std::iter::empty(), &local, &entries).any(|p| launchable(a, &p).is_some());
            (a.id.to_string(), snapshot.runs(a) || on_disk() || in_store(&store, a))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(id: &str) -> &'static KnownApp {
        APPS.iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn launchable_needs_a_real_exe() {
        let cursor = known("cursor");
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("Cursor.exe");
        assert!(launchable(cursor, exe.to_str().unwrap()).is_none(), "ярлык на удалённую программу");
        for n in ["Cursor.exe", "unins000.exe", "app.ico"] {
            std::fs::write(d.path().join(n), b"x").unwrap();
        }
        assert_eq!(launchable(cursor, &format!("\"{}\",0", exe.display())), Some(exe));
        assert!(launchable(cursor, d.path().join("unins000.exe").to_str().unwrap()).is_none());
        assert!(launchable(cursor, d.path().join("app.ico").to_str().unwrap()).is_none());
    }

    #[test]
    fn launchable_rejects_windowsapps_anywhere() {
        let app = KnownApp { exes: &["a.exe"], ..*known("cursor") };
        let d = tempfile::tempdir().unwrap();
        for dir in ["WindowsApps", "ok"] {
            std::fs::create_dir(d.path().join(dir)).unwrap();
            std::fs::write(d.path().join(dir).join("a.exe"), b"x").unwrap();
        }
        assert!(launchable(&app, d.path().join(r"WindowsApps\a.exe").to_str().unwrap()).is_none());
        assert!(launchable(&app, &format!("\"{}\",-101", d.path().join(r"ok\a.exe").display())).is_some());
        std::env::set_var("AIROUTE_TEST_DIR", d.path());
        assert!(launchable(&app, r"%AIROUTE_TEST_DIR%\ok\a.exe").is_some());
    }

    #[test]
    fn installed_apps_lists_every_known_app() {
        let m = installed_apps();
        println!("{m:?}");
        assert!(APPS.iter().all(|a| m.contains_key(a.id)));
    }

    fn entry(name: &str, icon: Option<&str>, loc: Option<&str>) -> UninstallEntry {
        UninstallEntry { display_name: name.into(), display_icon: icon.map(Into::into), install_location: loc.map(Into::into) }
    }

    #[test]
    fn candidate_paths_order() {
        let app = KnownApp { id: "x", name: "X", exes: &["Xx.exe", "Old.exe"], cli_namesake: false, stub: r"C:\stub\Xx.exe", start_names: &["Yy", "Xx"], appx: &[] };
        let list = vec![
            entry("xx Editor", Some(r"C:\i\icon.exe,0"), Some(r"C:\loc\")),
            entry("Not Xx", Some("no"), Some("no")),
            entry("XX", None, Some(r"D:\second")),
            entry("Xx empty", None, Some("")),
            entry("Xx root", None, Some(r"\")),
        ];
        let entries = LazyCell::new(move || list);
        let got: Vec<String> = candidates(&app, [r"C:\run\Xx.exe".to_string()].into_iter(), r"C:\L", &entries).collect();
        assert_eq!(got, [r"C:\run\Xx.exe", r"C:\stub\Xx.exe", r"C:\L\Programs\Xx\Xx.exe", r"C:\L\Programs\xx\Xx.exe", r"C:\L\Xx\Xx.exe",
                         r"C:\Program Files\Xx\Xx.exe", r"C:\i\icon.exe,0", r"C:\loc\Xx.exe", r"D:\second\Xx.exe"]);
    }

    #[test]
    fn renamed_editor_is_found_by_either_uninstall_name_but_not_the_terminal_one() {
        let cursor = APPS.iter().find(|a| a.id == "cursor").unwrap();
        for name in ["Cursor (User)", "Cursor", "Grok Build", "Grok Build (User)"] {
            assert!(name_starts(name, cursor.start_names), "{name}");
        }
        assert!(!name_starts("Grok Build CLI", cursor.start_names));
    }

    /// Было: Claude Code из winget показывался как установленный Claude, а «Запустить» запускало его без окна.
    #[test]
    fn claude_code_from_winget_is_not_the_desktop_program() {
        let claude = known("claude");
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("claude.exe");
        std::fs::write(&exe, b"x").unwrap();
        let folder = d.path().to_str().unwrap().to_string();
        let found = || {
            let list = vec![entry("Claude Code", None, Some(&folder))];
            let entries = LazyCell::new(move || list);
            let mine = candidates(claude, std::iter::empty(), &folder, &entries).filter(|p| p.starts_with(&folder));
            let mut mine = mine.filter_map(|p| launchable(claude, &p));
            mine.next()
        };
        assert_eq!(found(), None);
        std::fs::create_dir(d.path().join("resources")).unwrap();
        std::fs::write(d.path().join(r"resources\app.asar"), b"x").unwrap();
        assert_eq!(found(), Some(exe), "программа с окном");
        // заглушка Squirrel: файлов окна рядом с ней нет
        let stub = d.path().join("stub").join("claude.exe");
        std::fs::create_dir(d.path().join("stub")).unwrap();
        std::fs::write(&stub, b"x").unwrap();
        let text: &'static str = stub.to_str().unwrap().to_string().leak();
        assert_eq!(launchable(&KnownApp { stub: text, ..*claude }, text), Some(stub.clone()));
        assert_eq!(launchable(claude, text), None);
    }

    #[test]
    fn icon_spec_forms() {
        assert_eq!(split_icon_spec(r#" "C:\a b.exe",-101"#), (r"C:\a b.exe", -101));
        assert_eq!(split_icon_spec(r#""C:\a.exe""#), (r"C:\a.exe", 0));
        assert_eq!(split_icon_spec(r"C:\x,y\a.exe"), (r"C:\x,y\a.exe", 0));
    }

    #[test]
    fn store_packages_match_by_part_of_name() {
        let names = ["OpenAI.ChatGPT-Desktop", "openai.codex", "Claude", "Claude.Extra", "Ab.Claude"];
        let pick = |part| shortest_match(names.iter().copied(), part).map(|i| names[i]);
        assert_eq!(pick("Claude"), Some("Claude"));
        assert_eq!(pick("OpenAI.Codex"), Some("openai.codex"));
        assert_eq!(pick("OpenAI.ChatGPT"), Some("OpenAI.ChatGPT-Desktop"));
        assert_eq!(pick("Cursor"), None);
        let owned: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let found: Vec<_> = APPS.iter().filter(|a| in_store(&owned, a)).map(|a| a.id).collect();
        assert_eq!(found, ["claude", "chatgpt"]);
    }
}
