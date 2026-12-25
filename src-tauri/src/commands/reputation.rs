//! Репутация адреса выхода. В сеть ходит только check_reputation, и только по нажатию в окне.

use crate::queue::in_settings;
use crate::state::{load, lock, AppState};
use airoute_contract::{exit_address, RepPage, Reputation};
use airoute_core::config::{app_dir, Config};
use airoute_core::{check, platform, reputation};
use tauri::{AppHandle, Manager};

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Адрес выхода работающего прокси и его страна, как их знает связь.
fn exit(app: &AppHandle) -> Option<(String, String)> {
    let st = app.state::<AppState>();
    let phase = lock(&st.link).phase;
    let (ip, country) = (lock(&st.ip).clone(), lock(&st.country).clone());
    exit_address(phase, &ip, &country)?;
    Some((ip, country))
}

/// По последним четырём знакам человек узнаёт свой ключ.
fn tail(key: &str) -> String {
    key.chars().skip(key.chars().count().saturating_sub(4)).collect()
}

fn known(app: &AppHandle, c: &Config) -> Reputation {
    let report = exit(app).and_then(|(ip, _)| reputation::peek(&app_dir(), &ip, now()));
    Reputation { report, key_tail: tail(&c.proxycheck_key) }
}

#[tauri::command]
pub(crate) async fn get_reputation(app: AppHandle) -> Result<Reputation, String> {
    Ok(known(&app, &load()?))
}

#[tauri::command]
pub(crate) async fn check_reputation(app: AppHandle) -> Result<Reputation, String> {
    let c = load()?;
    if c.proxies.is_empty() {
        return Err("Сначала добавьте прокси.".into());
    }
    let (ip, country) = exit(&app).ok_or("AIRoute ещё не знает адрес выхода этого прокси. Дождитесь проверки связи.")?;
    let client = check::client_via_relay(c.relay_port, reputation::TIMEOUT);
    let subject = reputation::Subject { ip: &ip, country: &country, key: &c.proxycheck_key };
    // связь может уйти на перепроверку и во время вопросов, поэтому сравниваются сами прокси и адрес
    let unchanged = || load().is_ok_and(|after| after.active == c.active) && *lock(&app.state::<AppState>().ip) == ip;
    let report = reputation::check(&app_dir(), &reputation::Services::default(), &client, &subject, now(), unchanged).await?;
    Ok(Reputation { report: Some(report), key_tail: tail(&c.proxycheck_key) })
}

/// Сохранить ключ proxycheck.io; пустая строка убирает его.
#[tauri::command]
pub(crate) async fn set_reputation_key(app: AppHandle, key: String) -> Result<Reputation, String> {
    let key = reputation::clean_key(&key)?;
    in_settings(app, move |app| {
        let (c, ()) = Config::update(|c| {
            c.proxycheck_key = key;
            Ok(())
        })
        .map_err(|e| format!("Не удалось сохранить ключ: {e}"))?;
        reputation::forget_refusals(&app_dir());
        Ok(known(app, &c))
    })
    .await
}

/// Открыть в браузере одну из известных страниц.
#[tauri::command]
pub(crate) fn open_reputation_page(page: RepPage) {
    platform::open_path(std::path::Path::new(page.url()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_of_the_key_goes_to_the_window() {
        assert_eq!(tail("111111-222222-333333-4a4b"), "4a4b");
        assert_eq!(tail(""), "");
    }
}
