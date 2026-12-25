//! Запуск и перезапуск программ: напрямую по exe или через меню «Пуск».

use super::super::{KnownApp, APPS};
use super::discover::{candidates, entries, launchable, local_app_data};
use super::env::{expand_vars, flush_env_notify};
use super::process::{close, image_path, Snapshot};
use super::util::{on_com_thread, wide};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Столько программа может закрываться сама, пока её не завершат.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// Консольная программа без своего окна.
pub fn hide_console(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn open_path(p: &Path) {
    let _ = Command::new("explorer.exe").arg(p).spawn();
}

/// Запуск exe из его папки, не привязанный к AIRoute.
fn spawn_detached(exe: &Path) -> bool {
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    Command::new(exe).current_dir(dir).creation_flags(DETACHED_PROCESS).spawn().is_ok()
}

// ---------- меню «Пуск» ----------

/// Пункт меню «Пуск»: имя и идентификатор для shell:AppsFolder.
struct StartApp {
    name: String,
    id: String,
}

/// Имя объекта оболочки. Вызывать в потоке с COM.
fn display_name(item: &IShellItem, kind: SIGDN) -> windows::core::Result<String> {
    // SAFETY: строку выделяет оболочка, освобождаем её здесь же
    unsafe {
        let p: PWSTR = item.GetDisplayName(kind)?;
        let name = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0.cast_const().cast()));
        Ok(name)
    }
}

/// Всё, что есть в папке «Приложения» (оттуда же берёт список меню «Пуск»). Вызывать в потоке с COM.
fn start_apps() -> windows::core::Result<Vec<StartApp>> {
    let mut out = vec![];
    // SAFETY: обычные вызовы COM, объекты освобождаются при выходе из области
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            let mut got = 0;
            items.Next(&mut next, Some(&mut got))?;
            let Some(item) = next[0].take() else { break };
            if let (Ok(name), Ok(id)) = (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING)) {
                out.push(StartApp { name, id });
            }
        }
    }
    Ok(out)
}

/// Пункт, имя которого начинается с названия программы: самый короткий («Claude», а не «Claude via Proxy»),
/// из равных — первый по алфавиту. Названия пробуются по порядку: прежнее — только когда нынешнего нет.
fn pick_start_app<'a>(apps: &'a [StartApp], start_names: &[&str]) -> Option<&'a StartApp> {
    start_names.iter().find_map(|start_name| {
        let prefix = start_name.to_lowercase();
        let named = |a: &&StartApp| a.name.to_lowercase().starts_with(&prefix) && !a.name.to_lowercase().ends_with(" cli");
        apps.iter().filter(named).min_by_key(|a| (a.name.chars().count(), a.name.to_lowercase()))
    })
}

/// Действие по умолчанию, как двойной щелчок. Вызывать в потоке с COM.
fn shell_open(target: &str) -> bool {
    let file = wide(target);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // поток сразу завершится, поэтому запуск должен закончиться до возврата
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: строка живёт до конца вызова
    unsafe { ShellExecuteExW(&mut info) }.is_ok()
}

/// false — в «Пуске» программы нет или Windows не смогла её открыть.
fn start_menu_launch(start_names: &[&str]) -> bool {
    // программу запустит Проводник со своими переменными: он должен успеть узнать об изменённых
    flush_env_notify(Duration::from_secs(3));
    let opened = on_com_thread(|| {
        let apps = start_apps().unwrap_or_default();
        pick_start_app(&apps, start_names).is_some_and(|a| shell_open(&format!("shell:AppsFolder\\{}", a.id)))
    });
    opened.unwrap_or(false)
}

// ---------- запуск и перезапуск ----------

fn known_app(id: &str) -> Result<&'static KnownApp, String> {
    APPS.iter().find(|a| a.id == id).ok_or_else(|| "Неизвестная программа".into())
}

/// Чем запускать заново, по одному на каждое имя exe (редактор Antigravity IDE живёт отдельно от самой программы):
/// заглушка установщика надёжнее пути с номером версии, иначе exe закрытого процесса.
fn relaunch_paths(stub: &str, images: impl Iterator<Item = String>) -> Vec<String> {
    let name = |p: &str| p.rsplit('\\').next().unwrap_or_default().to_lowercase();
    let stub = Some(expand_vars(stub)).filter(|s| Path::new(s).is_file());
    let mut out: Vec<String> = vec![];
    for image in images.filter(|p| !p.is_empty()) {
        if out.iter().all(|taken| name(taken) != name(&image)) {
            out.push(stub.clone().filter(|s| name(s) == name(&image)).unwrap_or(image));
        }
    }
    out
}

pub fn restart_app(id: &str) -> Result<String, String> {
    let app = known_app(id)?;
    let pids = Snapshot::take().of(app);
    if pids.is_empty() {
        return Ok(format!("{} не запущен. Откройте его — он сразу пойдёт через прокси.", app.name));
    }
    let paths = relaunch_paths(app.stub, pids.iter().map(|&pid| image_path(pid)));
    close(&pids, CLOSE_WAIT);
    if Snapshot::take().runs(app) {
        return Err("Не удалось закрыть программу. Закройте её вручную и откройте снова.".into());
    }
    std::thread::sleep(Duration::from_millis(1200));
    let own = paths.iter().filter(|p| !p.to_lowercase().contains("\\windowsapps\\"));
    let direct = own.fold(false, |started, path| spawn_detached(Path::new(path)) || started);
    if direct || start_menu_launch(app.start_names) {
        Ok(format!("{} перезапущен.", app.name))
    } else {
        Ok(format!("{} закрыт. Откройте его снова вручную.", app.name))
    }
}

/// Закрывает программу так же, как перед перезапуском. Незапущенная — уже закрыта.
pub fn close_app(id: &str) -> Result<(), String> {
    let app = known_app(id)?;
    close(&Snapshot::take().of(app), CLOSE_WAIT);
    if Snapshot::take().runs(app) {
        return Err(format!("Не удалось закрыть {}. Закройте её вручную.", app.name));
    }
    Ok(())
}

/// Открывает программу: её exe, если он найден, иначе через меню «Пуск».
pub fn launch_app(id: &str) -> Result<String, String> {
    let app = known_app(id)?;
    if Snapshot::take().runs(app) {
        return Ok(format!("{} уже запущен.", app.name));
    }
    let entries = entries();
    let direct = candidates(app, std::iter::empty(), &local_app_data(), &entries).filter_map(|p| launchable(app, &p)).any(|exe| spawn_detached(&exe));
    if direct || start_menu_launch(app.start_names) {
        Ok(format!("{} запускается.", app.name))
    } else {
        Err(format!("{} не нашлась на этом компьютере.", app.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_start_entry_wins() {
        let apps: Vec<StartApp> = ["Claude via Proxy", "claude", "ChatGPT Classic", "ChatGPT", "Cursor b", "Cursor a", "My Claude"]
            .iter()
            .map(|n| StartApp { name: n.to_string(), id: format!("id of {n}") })
            .collect();
        let pick = |n| pick_start_app(&apps, &[n]).map(|a| a.id.as_str());
        assert_eq!(pick("Claude"), Some("id of claude"));
        assert_eq!(pick("ChatGPT"), Some("id of ChatGPT"));
        assert_eq!(pick("Cursor"), Some("id of Cursor a"), "равные по длине: первый по алфавиту");
        assert_eq!(pick("Antigravity"), None);
        // переименованный редактор: новое имя важнее прежнего, программа для терминала не в счёт
        let entry = |n: &str| StartApp { name: n.to_string(), id: format!("id of {n}") };
        let renamed = [entry("Cursor"), entry("Grok Build CLI"), entry("Grok Build")];
        let both = ["Grok Build", "Cursor"];
        assert_eq!(pick_start_app(&renamed, &both).map(|a| a.name.as_str()), Some("Grok Build"));
        assert_eq!(pick_start_app(&renamed[..2], &both).map(|a| a.name.as_str()), Some("Cursor"));
    }

    #[test]
    fn each_closed_program_of_one_switch_is_reopened() {
        let d = tempfile::tempdir().unwrap();
        let stub = d.path().join("Antigravity.exe");
        std::fs::write(&stub, b"x").unwrap();
        let stub = stub.to_str().unwrap();
        let running = [r"C:\v2\Antigravity.exe", "", r"C:\v2\Antigravity.exe", r"C:\ide\Antigravity IDE.exe"];
        let paths = relaunch_paths(stub, running.iter().map(|s| s.to_string()));
        assert_eq!(paths, [stub, r"C:\ide\Antigravity IDE.exe"]);
        // открыт только редактор: заглушка самой программы не подменяет его
        assert_eq!(relaunch_paths(stub, [running[3].to_string()].into_iter()), [running[3]]);
    }

    /// Только чтение: печатает пункты «Пуска» и выбранные для известных программ, ничего не запуская.
    #[test]
    #[ignore = "список программ этого компьютера, для сверки с Get-StartApps"]
    fn print_start_apps() {
        on_com_thread(|| {
            let apps = start_apps().unwrap();
            for a in &apps {
                println!("ENTRY\t{}\t{}", a.name, a.id);
            }
            for k in APPS {
                println!("PICK {:?} => {:?}", k.start_names, pick_start_app(&apps, k.start_names).map(|a| (&a.name, &a.id)));
            }
        })
        .unwrap();
    }
}
