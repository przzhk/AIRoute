//! Список прокси: добавить, изменить, удалить, выбрать, переставить, проверить задержку.

use crate::options::turn_everything_off;
use crate::pipeline::commit;
use crate::queue::in_settings;
use crate::state::{load, AppState};
use airoute_contract::{Applied, ParsedProxy};
use airoute_core::config::{self, ProxyEntry};
use airoute_core::proxy::{parse_link, parse_proxy};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub(crate) fn parse_proxy_cmd(raw: String) -> Result<ParsedProxy, String> {
    let p = parse_proxy(&raw)?;
    Ok(ParsedProxy { display: p.display() })
}

#[tauri::command]
pub(crate) async fn add_proxy(app: AppHandle, raw: String, name: String) -> Result<Applied, String> {
    let p = parse_proxy(&raw)?;
    let mut name = name.trim().to_string();
    // у прокси по ссылке имя берётся из неё самой
    if name.is_empty() {
        name = parse_link(&p.pass).and_then(Result::ok).map(|l| l.name).unwrap_or_default();
    }
    in_settings(app, move |app| {
        commit(app, |c| {
            if name.is_empty() {
                name = format!("Прокси {}", c.proxies.len() + 1);
            }
            p.refuse_own_relay(c.relay_port)?;
            let id = config::new_id();
            c.proxies.push(ProxyEntry { id: id.clone(), name, proxy: p });
            if c.proxies.len() == 1 {
                c.active = id;
            }
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn update_proxy(app: AppHandle, id: String, raw: String, name: String) -> Result<Applied, String> {
    let parsed = if raw.trim().is_empty() { None } else { Some(parse_proxy(&raw)?) };
    in_settings(app, move |app| {
        commit(app, |c| {
            let e = c.proxies.iter_mut().find(|e| e.id == id).ok_or("прокси не найден")?;
            if let Some(p) = parsed {
                p.refuse_own_relay(c.relay_port)?;
                e.proxy = p;
            }
            if !name.trim().is_empty() {
                e.name = name.trim().to_string();
            }
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn remove_proxy(app: AppHandle, id: String) -> Result<Applied, String> {
    in_settings(app, move |app| {
        let mut applied = commit(app, |c| {
            forget_proxy(c, &id);
            Ok(())
        })?;
        applied.msgs.push("Прокси удалён.".into());
        Ok(applied)
    })
    .await
}

/// Убрать прокси из настроек: общее для «Удалить» и уборки своего сервера.
pub(crate) fn forget_proxy(c: &mut config::Config, id: &str) {
    c.proxies.retain(|e| e.id != id);
    // удалён сам выбранный прокси или тот, на котором работали: возвращаться не к чему
    if c.home_proxy == id || c.active == id {
        c.home_proxy.clear();
    }
    if c.active == id {
        c.active = c.proxies.first().map(|e| e.id.clone()).unwrap_or_default();
    }
    // без прокси интеграции не нужны: выключаем, система вернётся как была
    if c.proxies.is_empty() {
        turn_everything_off(c);
    }
}

/// Выбрать активный прокси. Общее для окна и трея; только в потоке настроек.
pub(crate) fn set_active_now(app: &AppHandle, id: String) -> Result<Applied, String> {
    commit(app, |c| {
        if !c.proxies.iter().any(|e| e.id == id) {
            return Err("прокси не найден".into());
        }
        choose(c, id);
        Ok(())
    })
}

/// Выбор человека: возвращаться на прежний прокси после этого не нужно.
fn choose(c: &mut config::Config, id: String) {
    c.active = id;
    c.home_proxy.clear();
}

#[tauri::command]
pub(crate) async fn set_active(app: AppHandle, id: String) -> Result<Applied, String> {
    in_settings(app, move |app| set_active_now(app, id)).await
}

#[tauri::command]
pub(crate) async fn move_proxy(app: AppHandle, id: String, up: bool) -> Result<Applied, String> {
    in_settings(app, move |app| {
        commit(app, |c| {
            if let Some(i) = c.proxies.iter().position(|e| e.id == id) {
                let j = if up { i.checked_sub(1) } else { (i + 1 < c.proxies.len()).then_some(i + 1) };
                if let Some(j) = j {
                    c.proxies.swap(i, j);
                }
            }
            Ok(())
        })
    })
    .await
}

#[tauri::command]
pub(crate) async fn ping_proxy(app: AppHandle, id: String) -> Result<u64, String> {
    let c = load()?;
    let e = c.proxies.iter().find(|e| e.id == id).ok_or("прокси не найден")?.clone();
    let ports = app.state::<AppState>().singbox_ports().ok_or("релей не запущен")?;
    // сразу после добавления (окно спрашивает само) sing-box ещё поднимается; время ответа считается без этого
    if e.proxy.via_singbox() {
        ports.wait_start(&e.id, Duration::from_secs(10)).await;
    }
    let t = std::time::Instant::now();
    let _s = airoute_core::relay::open_tunnel(&e.proxy, &ports, &e.id, "api.anthropic.com:443", Duration::from_secs(10)).await?;
    Ok(t.elapsed().as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parsed_proxy_answer() {
        let v = serde_json::to_value(parse_proxy_cmd("1.2.3.4:80".into()).unwrap()).unwrap();
        let expected = parse_proxy("1.2.3.4:80").unwrap();
        assert_eq!(v, json!({"display": expected.display()}));
    }

    #[test]
    fn choosing_a_proxy_cancels_the_return() {
        let mut c = config::Config { active: "b".into(), home_proxy: "a".into(), ..Default::default() };
        choose(&mut c, "c".into());
        assert_eq!((c.active.as_str(), c.home_proxy.as_str()), ("c", ""));
    }
}
