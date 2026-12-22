//! Обновления: где искать, что ответить окну и установка.

use crate::diag::log_line;
use crate::lifecycle::{resume_after_update, stop_for_update};
use crate::pipeline::{commit, Applied};
use crate::queue::in_settings;
use crate::state::load;
use serde::Serialize;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

/// Откуда брать обновления, если в настройках ничего не указано: релизы на GitHub.
const DEFAULT_UPDATE_URL: &str = "https://github.com/przzhk/AIRoute/releases/latest/download/latest.json";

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

/// Свой адрес обновлений из настроек. None: поле пустое, обновления берутся с GitHub.
fn parse_update_url(raw: &str) -> Result<Option<url::Url>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match url::Url::parse(raw) {
        Ok(u) if u.scheme() == "https" && u.has_host() => Ok(Some(u)),
        _ => Err("Адрес обновлений должен начинаться с https://. Оставьте поле пустым, чтобы брать обновления с GitHub.".into()),
    }
}

async fn check_once(app: &AppHandle, url: &url::Url, proxy: Option<url::Url>) -> Result<Option<Update>, SourceError> {
    // Не останавливаем релей до скачивания, проверки подписи и распаковки.
    let owner = app.clone();
    let mut b = app
        .updater_builder()
        .on_before_exit(move || stop_for_update(&owner))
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
    let direct = match check_once(app, url, None).await {
        Ok(u) => return Ok(u),
        Err(e) => e,
    };
    let Ok(proxy) = format!("http://127.0.0.1:{relay_port}").parse() else { return Err(direct) };
    let via = match check_once(app, url, Some(proxy)).await {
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

fn own_address_message(e: &SourceError) -> &'static str {
    match e {
        SourceError::Silent(_) => "Этот адрес не отвечает, поэтому не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub.",
        SourceError::NotUpdates(_) => "По этому адресу нет файла обновлений AIRoute, поэтому он не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub.",
    }
}

pub(crate) struct Found {
    pub(crate) update: Option<Update>,
    /// Адрес из настроек не подошёл, поэтому ответ взят с GitHub.
    fallback: bool,
}

/// Ищет обновление по адресу из настроек, а если он не указан или не работает, то на GitHub.
pub(crate) async fn find_update(app: &AppHandle) -> Result<Found, String> {
    let c = load()?;
    let mut fallback = false;
    match parse_update_url(&c.update_url) {
        Ok(None) => {}
        Ok(Some(url)) => match check_source(app, &url, c.relay_port).await {
            Ok(update) => return Ok(Found { update, fallback }),
            Err(e) => {
                log_line(&format!("обновление: адрес из настроек не подошёл, проверяю на GitHub: {}", e.details()));
                fallback = true;
            }
        },
        Err(e) => {
            log_line(&format!("обновление: {e}"));
            fallback = true;
        }
    }
    let github: url::Url = DEFAULT_UPDATE_URL.parse().map_err(|e| format!("адрес обновлений: {e}"))?;
    match check_source(app, &github, c.relay_port).await {
        Ok(update) => Ok(Found { update, fallback }),
        Err(e) => {
            log_line(&format!("обновление: GitHub: {}", e.details()));
            Err(github_message(&e).into())
        }
    }
}

/// Найденное обновление: так его получают кнопка «Проверить» и событие "update".
#[derive(Clone, Serialize)]
pub(crate) struct Release {
    version: String,
    notes: Option<String>,
}

impl From<&Update> for Release {
    fn from(u: &Update) -> Self {
        Release { version: u.version.clone(), notes: u.body.clone() }
    }
}

/// Ответ окну на «Проверить обновления»: version и notes есть, только когда обновление есть.
#[derive(Serialize)]
pub(crate) struct UpdateInfo {
    available: bool,
    #[serde(flatten)]
    release: Option<Release>,
    fallback: bool,
}

fn update_info(release: Option<Release>, fallback: bool) -> UpdateInfo {
    UpdateInfo { available: release.is_some(), release, fallback }
}

#[tauri::command]
pub(crate) async fn check_update(app: AppHandle) -> Result<UpdateInfo, String> {
    let f = find_update(&app).await?;
    Ok(update_info(f.update.as_ref().map(Release::from), f.fallback))
}

/// Сохраняет свой адрес обновлений, только если по нему действительно лежит файл обновлений.
#[tauri::command]
pub(crate) async fn set_update_url(app: AppHandle, url: String) -> Result<Applied, String> {
    if let Some(u) = parse_update_url(&url)? {
        let port = load()?.relay_port;
        if let Err(e) = check_source(&app, &u, port).await {
            log_line(&format!("обновление: адрес {u} не сохранён: {}", e.details()));
            return Err(own_address_message(&e).into());
        }
    }
    in_settings(app, move |app| {
        commit(app, |c| {
            c.update_url = url.trim().to_string();
            Ok(())
        })
    })
    .await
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
    let u = find_update(app).await?.update.ok_or("Обновлений нет")?;
    if let Err(e) = u.download_and_install(|_, _| {}, || {}).await {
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
    fn update_address_is_optional_and_https_only() {
        assert!(parse_update_url("  ").unwrap().is_none());
        assert_eq!(parse_update_url(&format!(" {DEFAULT_UPDATE_URL} ")).unwrap().unwrap().as_str(), DEFAULT_UPDATE_URL);
        for bad in ["http://example.com/latest.json", "github.com/przzhk/AIRoute", "latest.json", "https://", "file:///C:/latest.json"] {
            assert_eq!(
                parse_update_url(bad).unwrap_err(),
                "Адрес обновлений должен начинаться с https://. Оставьте поле пустым, чтобы брать обновления с GitHub.",
                "{bad}"
            );
        }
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
    fn update_address_error_texts() {
        let (silent, wrong) = (SourceError::Silent(String::new()), SourceError::NotUpdates(String::new()));
        assert_eq!(github_message(&silent), "Не удалось проверить обновления: GitHub не отвечает. Проверьте интернет и попробуйте ещё раз.");
        assert_eq!(github_message(&wrong), "Не удалось проверить обновления: GitHub прислал неожиданный ответ. Попробуйте позже.");
        assert_eq!(own_address_message(&silent), "Этот адрес не отвечает, поэтому не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub.");
        assert_eq!(
            own_address_message(&wrong),
            "По этому адресу нет файла обновлений AIRoute, поэтому он не сохранён. Оставьте поле пустым, чтобы брать обновления с GitHub."
        );
    }

    fn info(found: Option<(String, Option<String>)>, fallback: bool) -> serde_json::Value {
        serde_json::to_value(update_info(found.map(|(version, notes)| Release { version, notes }), fallback)).unwrap()
    }

    #[test]
    fn update_answer_has_version_only_when_available() {
        use serde_json::json;
        assert_eq!(info(Some(("3.0.0".into(), Some("что нового".into()))), false), json!({"available": true, "version": "3.0.0", "notes": "что нового", "fallback": false}));
        assert_eq!(info(Some(("3.0.0".into(), None)), true), json!({"available": true, "version": "3.0.0", "notes": null, "fallback": true}));
        assert_eq!(info(None, true), json!({"available": false, "fallback": true}));
    }
}
