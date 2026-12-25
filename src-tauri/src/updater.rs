//! Обновления: проверка на GitHub, что ответить окну и установка.

use crate::diag::log_line;
use crate::lifecycle::{resume_after_update, stop_for_update};
use crate::state::load;
use crate::view::push_state_off_worker;
use airoute_contract::{Release, UpdateInfo, UpdateProgress};
use airoute_core::config;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Единственный источник обновлений: релизы на GitHub.
const UPDATE_URL: &str = "https://github.com/przzhk/AIRoute/releases/latest/download/latest.json";

/// Почему источник обновлений не подошёл. Внутри подробности для журнала.
#[derive(Debug)]
enum SourceError {
    /// Сервер не ответил.
    Silent(String),
    /// Ответил, но это не файл обновлений.
    NotUpdates(String),
}

impl SourceError {
    fn details(&self) -> &str {
        match self {
            SourceError::Silent(s) | SourceError::NotUpdates(s) => s,
        }
    }
}

impl From<tauri_plugin_updater::Error> for SourceError {
    fn from(e: tauri_plugin_updater::Error) -> Self {
        match &e {
            tauri_plugin_updater::Error::Reqwest(r) if !r.is_decode() => SourceError::Silent(e.to_string()),
            _ => SourceError::NotUpdates(e.to_string()),
        }
    }
}

/// Столько загрузка терпит молчание сервера: без предела «Устанавливаю…» висело бы до перезапуска программы.
const STALL: Duration = Duration::from_secs(60);

async fn check_once(app: &AppHandle, url: &url::Url, proxy: Option<url::Url>, stall: Duration) -> Result<Option<Update>, SourceError> {
    // Не останавливаем релей до скачивания, проверки подписи и распаковки.
    let owner = app.clone();
    let mut b = app
        .updater_builder()
        .on_before_exit(move || stop_for_update(&owner))
        .configure_client(move |client| client.read_timeout(stall))
        .endpoints(vec![url.clone()])?;
    if let Some(p) = proxy {
        b = b.proxy(p);
    }
    let updater = b.build()?;
    match tokio::time::timeout(Duration::from_secs(20), updater.check()).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(SourceError::Silent("нет ответа за 20 секунд".into())),
    }
}

/// Спрашивает один источник: сначала напрямую, потом через свой же прокси.
async fn check_source(app: &AppHandle, url: &url::Url, relay_port: u16) -> Result<Option<Update>, SourceError> {
    let direct = match check_once(app, url, None, STALL).await {
        Ok(u) => return Ok(u),
        Err(e) => e,
    };
    let Ok(proxy) = format!("http://127.0.0.1:{relay_port}").parse() else { return Err(direct) };
    let via = match check_once(app, url, Some(proxy), STALL).await {
        Ok(u) => return Ok(u),
        Err(e) => e,
    };
    Err(combine_errors(direct, via))
}

/// Оба пути не сработали: «Не отвечает» только если молчали оба.
fn combine_errors(direct: SourceError, via: SourceError) -> SourceError {
    let text = format!("{}; через прокси: {}", direct.details(), via.details());
    match (direct, via) {
        (SourceError::Silent(_), SourceError::Silent(_)) => SourceError::Silent(text),
        _ => SourceError::NotUpdates(text),
    }
}

fn github_message(e: &SourceError) -> &'static str {
    match e {
        SourceError::Silent(_) => "Не удалось проверить обновления: GitHub не отвечает. Проверьте интернет и попробуйте ещё раз.",
        SourceError::NotUpdates(_) => "Не удалось проверить обновления: GitHub прислал неожиданный ответ. Попробуйте позже.",
    }
}

fn last_check_file() -> PathBuf {
    config::app_dir().join("last-update-check")
}

/// Когда последний раз получилось проверить обновления (мс с 1970). Отдельным файлом: настройки ради этого
/// не переписываются, и в их экспорт отметка не попадает.
pub(crate) fn last_check() -> Option<i64> {
    read_check(&last_check_file())
}

fn read_check(file: &Path) -> Option<i64> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok().filter(|&ms| ms > 0)
}

fn save_check(file: &Path, ms: i64) -> Result<(), String> {
    airoute_core::owned::write_atomic(file, ms.to_string().as_bytes())
}

pub(crate) async fn find_update(app: &AppHandle) -> Result<Option<Update>, String> {
    let c = load()?;
    let github: url::Url = UPDATE_URL.parse().map_err(|e| format!("адрес обновлений: {e}"))?;
    match check_source(app, &github, c.relay_port).await {
        Ok(update) => {
            if let Err(e) = save_check(&last_check_file(), chrono::Utc::now().timestamp_millis()) {
                log_line(&format!("обновление: {e}"));
            }
            push_state_off_worker(app).await;
            Ok(update)
        }
        Err(e) => {
            log_line(&format!("обновление: GitHub: {}", e.details()));
            Err(github_message(&e).into())
        }
    }
}

/// Найденное обновление: так его получают кнопка «Проверить» и событие "update".
pub(crate) fn release_of(u: &Update) -> Release {
    Release { version: u.version.clone(), notes: u.body.clone() }
}

fn update_info(release: Option<Release>) -> UpdateInfo {
    UpdateInfo { available: release.is_some(), release }
}

#[tauri::command]
pub(crate) async fn check_update(app: AppHandle) -> Result<UpdateInfo, String> {
    let update = find_update(&app).await?;
    Ok(update_info(update.as_ref().map(release_of)))
}

/// Считает скачанное и говорит, когда пора сообщить окну: только если число процентов изменилось.
#[derive(Default)]
struct Downloaded {
    bytes: u64,
    told: Option<UpdateProgress>,
}

impl Downloaded {
    fn add(&mut self, chunk: usize, total: Option<u64>) -> Option<UpdateProgress> {
        self.bytes += chunk as u64;
        let percent = total.filter(|&t| t > 0).map(|t| (self.bytes.saturating_mul(100) / t).min(100) as u8);
        let now = UpdateProgress { percent };
        (self.told.replace(now) != Some(now)).then_some(now)
    }
}

/// Итог идущей установки: None — пока не было ошибки.
static INSTALL: tokio::sync::Mutex<Option<String>> = tokio::sync::Mutex::const_new(None);

/// Кнопки «Обновить» в шапке и «Установить» в настройках могут нажать обе. Второй вызов не качает
/// установщик ещё раз, а дожидается первого и отвечает тем же.
#[tauri::command]
pub(crate) async fn install_update(app: AppHandle) -> Result<(), String> {
    let (mut failure, first) = match INSTALL.try_lock() {
        Ok(failure) => (failure, true),
        Err(_) => (INSTALL.lock().await, false),
    };
    if first {
        *failure = download_and_restart(&app).await.err();
    }
    failure.clone().map_or(Ok(()), Err)
}

async fn download_and_restart(app: &AppHandle) -> Result<(), String> {
    // окно с ходом загрузки не должно исчезнуть из памяти, пока она идёт
    let _window = crate::window::hold();
    let u = find_update(app).await?.ok_or("Обновлений нет")?;
    let mut downloaded = Downloaded::default();
    let window = app.clone();
    let progress = move |chunk, total| {
        if let Some(p) = downloaded.add(chunk, total) {
            let _ = window.emit("update_progress", p);
        }
    };
    if let Err(e) = u.download_and_install(progress, || {}).await {
        log_line(&format!("обновление: {e}"));
        let owner = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || resume_after_update(&owner)).await;
        return Err(e.to_string());
    }
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_come_only_from_this_repository() {
        assert_eq!(UPDATE_URL, "https://github.com/przzhk/AIRoute/releases/latest/download/latest.json");
    }

    /// Подставной источник: отдаёт описание версии, а установщик начинает и замолкает.
    fn stalling_source() -> url::Url {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let url = format!("{base}/latest.json").parse().unwrap();
        std::thread::spawn(move || {
            let mut silent = vec![];
            for mut s in server.incoming().flatten() {
                let mut request = [0u8; 4096];
                let n = s.read(&mut request).unwrap_or(0);
                if request[..n].starts_with(b"GET /latest.json") {
                    let body = format!(r#"{{"version":"99.0.0","platforms":{{"windows-x86_64":{{"signature":"-","url":"{base}/setup.exe"}}}}}}"#);
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                } else {
                    let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nначало");
                    silent.push(s);
                }
            }
        });
        url
    }

    #[cfg(windows)]
    #[test]
    fn a_stalled_download_fails() {
        let app = tauri::Builder::default().any_thread().plugin(tauri_plugin_updater::Builder::new().build()).build(tauri::generate_context!()).unwrap();
        let url = stalling_source();
        tauri::async_runtime::block_on(async {
            let update = check_once(app.handle(), &url, None, Duration::from_secs(1)).await.unwrap().expect("версия новее");
            let download = tokio::time::timeout(Duration::from_secs(10), update.download(|_, _| {}, || {})).await;
            assert!(matches!(download, Ok(Err(_))), "загрузка так и ждёт молчащий сервер");
        });
    }

    /// Без этого старый установщик с настоящей подписью можно выдать за новую версию.
    #[test]
    fn the_version_must_be_signed() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["plugins"]["updater"]["requireSignedVersion"], true);
    }

    #[test]
    fn page_without_version_is_not_an_update_file() {
        let e = serde_json::from_str::<ProbeRelease>(r#"{"payload":{},"meta":{}}"#).unwrap_err();
        assert!(matches!(SourceError::from(tauri_plugin_updater::Error::from(e)), SourceError::NotUpdates(_)));
        assert!(matches!(SourceError::from(tauri_plugin_updater::Error::ReleaseNotFound), SourceError::NotUpdates(_)));
    }

    #[derive(Debug, serde::Deserialize)]
    struct ProbeRelease {
        #[allow(dead_code)]
        version: String,
    }

    #[test]
    fn both_routes_silent_means_server_is_silent() {
        use SourceError::{NotUpdates, Silent};
        let e = combine_errors(Silent("a".into()), Silent("b".into()));
        assert!(matches!(&e, Silent(t) if t == "a; через прокси: b"), "{e:?}");
        for (x, y) in [(Silent("a".into()), NotUpdates("b".into())), (NotUpdates("a".into()), Silent("b".into()))] {
            assert!(matches!(combine_errors(x, y), NotUpdates(t) if t == "a; через прокси: b"));
        }
    }

    #[test]
    fn update_error_texts() {
        let (silent, wrong) = (SourceError::Silent(String::new()), SourceError::NotUpdates(String::new()));
        assert_eq!(github_message(&silent), "Не удалось проверить обновления: GitHub не отвечает. Проверьте интернет и попробуйте ещё раз.");
        assert_eq!(github_message(&wrong), "Не удалось проверить обновления: GitHub прислал неожиданный ответ. Попробуйте позже.");
    }

    fn info(found: Option<(String, Option<String>)>) -> serde_json::Value {
        serde_json::to_value(update_info(found.map(|(version, notes)| Release { version, notes }))).unwrap()
    }

    #[test]
    fn update_answer_has_version_only_when_available() {
        use serde_json::json;
        assert_eq!(info(Some(("3.0.0".into(), Some("что нового".into())))), json!({"available": true, "version": "3.0.0", "notes": "что нового"}));
        assert_eq!(info(Some(("3.0.0".into(), None))), json!({"available": true, "version": "3.0.0", "notes": null}));
        assert_eq!(info(None), json!({"available": false}));
    }

    #[test]
    fn last_check_is_remembered_and_absent_at_first() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("last-update-check");
        assert_eq!(read_check(&file), None);
        save_check(&file, 1_800_000_000_123).unwrap();
        assert_eq!(read_check(&file), Some(1_800_000_000_123));
        std::fs::write(&file, "мусор").unwrap();
        assert_eq!(read_check(&file), None);
    }

    #[test]
    fn progress_is_told_once_per_percent() {
        let percent = |p: Option<UpdateProgress>| p.map(|p| p.percent);
        let mut d = Downloaded::default();
        assert_eq!(percent(d.add(10, Some(1000))), Some(Some(1)));
        assert_eq!(percent(d.add(1, Some(1000))), None);
        assert_eq!(percent(d.add(989, Some(1000))), Some(Some(100)));
        assert_eq!(percent(d.add(5, Some(1000))), None, "больше ста не бывает");
        let mut unknown = Downloaded::default();
        assert_eq!(percent(unknown.add(10, None)), Some(None));
        assert_eq!(percent(unknown.add(10, None)), None);
    }
}
