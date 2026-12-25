//! Запуск и перезапуск программ: напрямую по exe или через меню «Пуск».

use super::super::{KnownApp, APPS};
use super::discover::{candidates, entries, launchable, local_app_data};
use super::env::{expand_vars, flush_env_notify, get_user_env_opt};
use super::process::{image_path, kill, Snapshot};
use super::util::on_com_thread;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use windows::core::PWSTR;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Консольная программа без своего окна.
pub fn hide_console(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn open_path(p: &Path) {
    let _ = Command::new("explorer.exe").arg(p).spawn();
}

/// Переменные прокси для запускаемой программы — как в реестре сейчас. У самой AIRoute они с её запуска: тогда
/// их могло ещё не быть (она пишет их позже), а убранные с тех пор остались.
fn proxy_env(command: &mut Command, user: impl Fn(&str) -> Result<Option<String>, String>, machine: impl Fn(&str) -> Option<String>) {
    for name in ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY"] {
        // реестр не прочитался — оставляем как есть
        let Ok(own) = user(name) else { continue };
        // без своей у программы, открытой из Windows, была бы общая переменная компьютера
        match own.or_else(|| machine(name)) {
            Some(value) => command.env(name, expand_vars(&value)),
            None => command.env_remove(name),
        };
    }
}

fn machine_env(name: &str) -> Option<String> {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    key.ok()?.get_value(name).ok()
}

/// Запуск exe из его папки, не привязанный к AIRoute.
fn detached(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.current_dir(exe.parent().unwrap_or(Path::new(""))).creation_flags(DETACHED_PROCESS);
    proxy_env(&mut command, get_user_env_opt, machine_env);
    command
}

fn spawn_detached(exe: &Path) -> bool {
    detached(exe).spawn().is_ok()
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

/// false — в «Пуске» программы нет или Проводник не запустился.
fn start_menu_launch(start_names: &[&str]) -> bool {
    // программу запустит Проводник со своими переменными: он должен успеть узнать об изменённых
    flush_env_notify(Duration::from_secs(3));
    let id = on_com_thread(|| {
        let apps = start_apps().unwrap_or_default();
        pick_start_app(&apps, start_names).map(|a| a.id.clone())
    });
    // открывает Проводник, а не мы: открытая нами программа из Win32 получила бы переменные AIRoute
    id.flatten().is_some_and(|id| Command::new("explorer.exe").arg(format!("shell:AppsFolder\\{id}")).spawn().is_ok())
}

// ---------- запуск и перезапуск ----------

fn known_app(id: &str) -> Result<&'static KnownApp, String> {
    APPS.iter().find(|a| a.id == id).ok_or_else(|| "Неизвестная программа".into())
}

/// Чем запускать заново: заглушка установщика надёжнее пути с номером версии, иначе exe закрытого процесса.
fn relaunch_path(app: &KnownApp, pids: &[u32]) -> String {
    if !app.stub.is_empty() {
        let stub = expand_vars(app.stub);
        if Path::new(&stub).is_file() {
            return stub;
        }
    }
    pids.iter().map(|&pid| image_path(pid)).find(|p| !p.is_empty()).unwrap_or_default()
}

pub fn restart_app(id: &str) -> Result<String, String> {
    let app = known_app(id)?;
    let pids = Snapshot::take().of(app);
    if pids.is_empty() {
        return Ok(format!("{} не запущен. Откройте его — он сразу пойдёт через прокси.", app.name));
    }
    let path = relaunch_path(app, &pids);
    kill(&pids);
    if Snapshot::take().runs(app) {
        return Err("Не удалось закрыть программу. Закройте её вручную и откройте снова.".into());
    }
    std::thread::sleep(Duration::from_millis(1200));
    let direct = !path.is_empty() && !path.to_lowercase().contains("\\windowsapps\\") && spawn_detached(Path::new(&path));
    if direct || start_menu_launch(app.start_names) {
        Ok(format!("{} перезапущен.", app.name))
    } else {
        Ok(format!("{} закрыт. Откройте его снова вручную.", app.name))
    }
}

/// Закрывает программу так же, как перед перезапуском. Незапущенная — уже закрыта.
pub fn close_app(id: &str) -> Result<(), String> {
    let app = known_app(id)?;
    kill(&Snapshot::take().of(app));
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
    let direct = candidates(app, std::iter::empty(), &local_app_data(), &entries).filter_map(|p| launchable(&p)).any(|exe| spawn_detached(&exe));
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

    /// Было: программа получала переменные, с которыми запускалась сама AIRoute, и после «Перезапустить» шла напрямую.
    #[test]
    fn a_started_program_gets_the_proxy_variables_of_now() {
        let envs = |command: &Command| -> std::collections::BTreeMap<String, Option<String>> {
            command.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))).collect()
        };
        let mut command = Command::new("x.exe");
        let user = |name: &str| match name {
            "HTTPS_PROXY" => Ok(Some("http://127.0.0.1:1".to_string())),
            _ => Ok(None),
        };
        proxy_env(&mut command, user, |name| (name != "HTTP_PROXY").then(|| "общая".to_string()));
        let want = [("HTTPS_PROXY", Some("http://127.0.0.1:1")), ("HTTP_PROXY", None), ("NO_PROXY", Some("общая"))];
        assert_eq!(envs(&command), want.map(|(k, v)| (k.to_string(), v.map(str::to_string))).into());
        let mut unread = Command::new("x.exe");
        proxy_env(&mut unread, |_| Err("реестр не читается".into()), |_| None);
        assert!(envs(&unread).is_empty());
        // настоящий запуск задаёт все три: значение или удаление
        assert_eq!(envs(&detached(Path::new("x.exe"))).len(), 3);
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
