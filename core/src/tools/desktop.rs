//! Программы с окнами, которые AIRoute ставит по кнопке: Claude, ChatGPT, Antigravity и Grok Build. Файл берётся
//! с адреса самого издателя через прокси человека и запускается только с его подписью.
//!
//! - Claude и ChatGPT — пакеты MSIX со службой Windows, поэтому Add-AppxPackage нужны права администратора: один
//!   вопрос Windows, и только тому же пользователю, чтобы программа не встала чужой учётной записи.
//! - Antigravity (NSIS) и Grok Build (Inno) ставятся для одного пользователя без прав, тихими ключами.

use super::install::{
    cancellable, client, download, file_error, get, get_bytes, powershell, proxy_env, room, signed_by, turn, wait, Cancel, Machine, Progress, Run, Setup,
    Stage, Work, BAD_ANSWER, NOT_THERE,
};
use airoute_contract::{AppId, AppOffer, Way};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Где взять адрес скачивания; в парах сначала x64, потом ARM64.
pub enum Source {
    /// Постоянный адрес, возможно с перенаправлением.
    Direct([&'static str; 2]),
    /// Ссылка на странице издателя с этим концом.
    Page { url: &'static str, ends: [&'static str; 2] },
    /// Поле downloadUrl в ответе издателя.
    Json([&'static str; 2]),
}

pub enum Kind {
    Msix,
    /// Установщик с тихими ключами.
    Exe(&'static [&'static str]),
}

pub struct Program {
    pub app: AppId,
    pub source: Source,
    /// Начало адреса, с которого только и может прийти файл: https и сервер издателя.
    pub from: &'static str,
    pub signer: &'static str,
    /// Сколько нужно свободного места.
    pub space: u64,
    /// Сколько скачивать, МБ, для кнопки.
    pub size_mb: u32,
    pub kind: Kind,
    /// Где скачать самому.
    pub page: &'static str,
}

impl Program {
    /// Как предложить программу человеку; `can_elevate` — даст ли Windows права ему же.
    pub fn offer(&self, can_elevate: bool) -> AppOffer {
        let way = match self.kind {
            Kind::Exe(_) => Way::Direct,
            Kind::Msix if can_elevate => Way::AsksWindows,
            Kind::Msix => Way::Page,
        };
        AppOffer { id: self.app, size_mb: self.size_mb, way, store: self.page.starts_with("ms-windows-store:") }
    }
}

pub static PROGRAMS: [Program; 4] = [
    Program {
        app: AppId::Claude,
        source: Source::Direct([
            "https://claude.ai/api/desktop/win32/x64/msix/latest/redirect",
            "https://claude.ai/api/desktop/win32/arm64/msix/latest/redirect",
        ]),
        from: "https://downloads.claude.ai/",
        signer: "Anthropic, PBC",
        space: 2_000_000_000,
        size_mb: 320,
        kind: Kind::Msix,
        page: "https://claude.com/download",
    },
    Program {
        app: AppId::ChatGpt,
        source: Source::Direct([
            "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-x64.msix",
            "https://persistent.oaistatic.com/codex-app-prod/ChatGPT-arm64.msix",
        ]),
        from: "https://persistent.oaistatic.com/",
        // пакет подписывает Microsoft Store, в сертификате — номер издателя OpenAI
        signer: "50BDFD77-8903-4850-9FFE-6E8522F64D5B",
        space: 4_000_000_000,
        size_mb: 860,
        kind: Kind::Msix,
        page: "ms-windows-store://pdp/?productid=9PLM9XGG6VKS",
    },
    Program {
        app: AppId::Antigravity,
        source: Source::Page {
            url: "https://antigravity.google/download/",
            ends: ["/windows-x64/Antigravity-x64.exe", "/windows-arm/Antigravity-arm64.exe"],
        },
        // сервер общий для всех клиентов Google, поэтому проверяется и хранилище
        from: "https://storage.googleapis.com/antigravity-public/",
        signer: "Google LLC",
        space: 1_500_000_000,
        size_mb: 200,
        kind: Kind::Exe(&["/S"]),
        page: "https://antigravity.google/download/",
    },
    Program {
        app: AppId::Cursor,
        source: Source::Json([
            "https://cursor.com/api/download?platform=win32-x64-user&releaseTrack=stable",
            "https://cursor.com/api/download?platform=win32-arm64-user&releaseTrack=stable",
        ]),
        from: "https://downloads.cursor.com/",
        signer: "Anysphere, Inc.",
        space: 1_500_000_000,
        size_mb: 180,
        // !runcode — не открывать программу после установки
        kind: Kind::Exe(&["/VERYSILENT", "/SUPPRESSMSGBOXES", "/SP-", "/NORESTART", "/MERGETASKS=!runcode"]),
        page: "https://cursor.com/download",
    },
];

pub fn program(app: AppId) -> &'static Program {
    PROGRAMS.iter().find(|p| p.app == app).expect("каждая программа из договора есть в списке")
}

pub(super) async fn install(program: &Program, setup: &Setup, machine: &dyn Machine, progress: Progress<'_>, cancel: &Cancel) -> Result<(), String> {
    // пакет ChatGPT на медленном прокси не успеть за то время, что хватает программам для терминала
    let limit = setup.limit * 4;
    let work = Work::new(&setup.temp)?;
    let fetched = async {
        progress(Stage::Prepare, None);
        if matches!(program.kind, Kind::Msix) && !machine.can_elevate() {
            return Err(NEEDS_ADMIN.to_string());
        }
        room(machine, &[&setup.temp, &setup.places.local, &setup.system_root], program.space)?;
        let file = fetch(program, setup, &work.0, progress).await?;
        // открыт только на чтение, пока не закончит установщик: после проверки подписи файл не подменить
        let held = hold(&file).map_err(|e| file_error(&e))?;
        signed_by(machine, &file, program.signer)?;
        Ok((file, held, turn(setup, progress).await))
    };
    let (file, _held, _turn) = cancellable(limit, cancel, fetched).await?;
    // отсюда отмены нет: прерванная на середине установка оставила бы программу сломанной
    let run = tokio::time::timeout(limit, run(program, setup, machine, file, &work.0, progress));
    run.await.unwrap_or_else(|_| Err(super::install::TOO_LONG.into()))
}

/// Скачивает установщик в `work`.
async fn fetch(program: &Program, setup: &Setup, work: &Path, progress: Progress<'_>) -> Result<PathBuf, String> {
    let http = client(&setup.proxy)?;
    let arch = usize::from(setup.arm64);
    let url = match program.source {
        Source::Direct(urls) => urls[arch].to_string(),
        Source::Page { url, ends } => {
            let page = get_bytes(&http, url).await?;
            link_on_page(&String::from_utf8_lossy(&page), program.from, ends[arch]).ok_or(BAD_ANSWER)?
        }
        Source::Json(urls) => {
            let answer: serde_json::Value = serde_json::from_slice(&get_bytes(&http, urls[arch]).await?).map_err(|_| BAD_ANSWER)?;
            let link = answer["downloadUrl"].as_str().ok_or(BAD_ANSWER)?;
            if !link.starts_with(program.from) {
                return Err(ELSEWHERE.into());
            }
            link.to_string()
        }
    };
    let response = get(&http, &url).await?;
    // после перенаправлений: файл должен прийти с сервера издателя по https
    if !response.url().as_str().starts_with(program.from) {
        return Err(ELSEWHERE.into());
    }
    let file = work.join(if matches!(program.kind, Kind::Msix) { "setup.msix" } else { "setup.exe" });
    download(response, &file, progress).await?;
    Ok(file)
}

/// Первая ссылка на странице с этими началом и концом.
fn link_on_page(page: &str, start: &str, end: &str) -> Option<String> {
    let links = page.match_indices(start).filter_map(|(at, _)| page[at..].split(['"', '\'', ' ', '<', '>', '\\', '\r', '\n']).next());
    links.into_iter().find(|link| link.ends_with(end)).map(str::to_string)
}

fn hold(file: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    // FILE_SHARE_READ: читать и запускать можно, писать, переименовывать и удалять — нет
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1);
    options.open(file)
}

async fn run(program: &Program, setup: &Setup, machine: &dyn Machine, file: PathBuf, work: &Path, progress: Progress<'_>) -> Result<(), String> {
    progress(Stage::Install, None);
    let run = match program.kind {
        Kind::Msix => Run {
            program: powershell(&setup.system_root),
            args: ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &add_package(&file)].map(String::from).to_vec(),
            dir: setup.system_root.join("System32"),
            elevated: true,
            ..Run::default()
        },
        Kind::Exe(args) => Run {
            program: file,
            args: args.iter().map(|a| a.to_string()).collect(),
            env: proxy_env(&setup.proxy),
            env_remove: vec!["PSModulePath"],
            dir: work.to_path_buf(),
            ..Run::default()
        },
    };
    let mut running = machine.start(run).map_err(|e| file_error(&e))?;
    let (code, _) = wait(running.as_mut()).await;
    match program.kind {
        _ if code == 0 => {}
        Kind::Msix => return Err(windows_refused(code)),
        Kind::Exe(_) => return Err(format!("Установщик завершился с кодом {code}. Закройте программу, если она открыта, и попробуйте ещё раз.")),
    }
    // пакет и запись об установке видны не в тот же миг
    for _ in 0..10 {
        if machine.installed(program.app) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(NOT_THERE.into())
}

/// Add-AppxPackage, отдающий код ошибки развёртывания кодом выхода.
fn add_package(file: &Path) -> String {
    // в строке PowerShell удваиваются все виды одинарных кавычек, «типографские» тоже
    let path: String = file.to_string_lossy().chars().flat_map(|c| std::iter::repeat_n(c, if "'‘’‚‛".contains(c) { 2 } else { 1 })).collect();
    format!(
        "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; try {{ Add-AppxPackage -Path '{path}' }} \
         catch {{ if ($_.Exception.Message -match 'HRESULT: (0x[0-9A-Fa-f]{{8}})') {{ exit [int]$matches[1] }}; exit $_.Exception.HResult }}"
    )
}

const NEEDS_ADMIN: &str = "Для этой программы нужны права администратора. Откройте страницу загрузки или обратитесь к тому, кто управляет компьютером.";
const ELSEWHERE: &str = "Адрес скачивания ведёт не на сайт издателя, поэтому файл не скачивался. Откройте страницу загрузки и установите вручную.";
const REFUSED: &str = "Вы не разрешили установку в окне Windows. Попробуйте ещё раз и выберите «Да».";

/// Что ответила Windows на установку пакета: ERROR_CANCELLED от её вопроса или код развёртывания.
/// https://learn.microsoft.com/en-us/windows/win32/appxpkg/troubleshooting
fn windows_refused(code: i32) -> String {
    match code as u32 {
        1223 => REFUSED.into(),
        0x8007_3D28 => NEEDS_ADMIN.into(),
        0x8007_3CFF => "Windows не разрешает ставить приложения не из Microsoft Store. Разрешите это в параметрах Windows или установите программу из Store.".into(),
        0x8007_3D01 => "Установка приложений запрещена политикой этого компьютера. Обратитесь к тому, кто им управляет.".into(),
        0x8007_3D02 => "Программа сейчас открыта. Закройте её и попробуйте ещё раз.".into(),
        0x8007_3CF4 => "Не хватает места на диске: освободите его и попробуйте ещё раз.".into(),
        0x8007_3CFD => "Нужна Windows 10 версии 2004 или новее.".into(),
        code => format!("Windows не установила программу (код 0x{code:08X}). Откройте страницу загрузки и установите вручную."),
    }
}

#[cfg(test)]
mod tests;
