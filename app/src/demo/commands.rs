//! Команды программы.

use super::js::{get, object, to_js};
use super::{data, now, param, state, wait};
use airoute_contract::{LatencyPoint, LinkPhase, Stats};
use js_sys::Object;
use std::cell::{Cell, RefCell};
use std::future::Future;
use wasm_bindgen::JsValue;

thread_local! {
    /// Что установлено: ответ get_installed_apps.
    static INSTALLED: RefCell<Object> = RefCell::default();
    /// Номер последнего включения или выключения: запоздавшая связь после выключения не нужна.
    static TURN: Cell<u32> = const { Cell::new(0) };
}

pub fn init(installed: Object) {
    INSTALLED.set(installed);
}

/// Включение, как в программе: сначала «запускается», потом связь. Состояние меняется сразу, при вызове.
fn power(on: bool) -> Result<impl Future<Output = Result<(), JsValue>>, JsValue> {
    let mine = TURN.get() + 1;
    TURN.set(mine);
    state::set_phase(if on { LinkPhase::Starting } else { LinkPhase::Off })?;
    Ok(async move {
        if on {
            wait(900).await;
            if mine == TURN.get() {
                state::set_phase(LinkPhase::Online)?;
            }
        }
        Ok(())
    })
}

pub fn toggle_power() -> Result<impl Future<Output = Result<(), JsValue>>, JsValue> {
    power(!state::read()?.on)
}

/// Без связи замеры кончаются там, где она пропала; при обрыве дальше идут неудачные.
fn latency() -> Result<Vec<LatencyPoint>, JsValue> {
    let link = state::read()?.link;
    let all = data::latency(now());
    if link.phase == LinkPhase::Online {
        return Ok(all);
    }
    let lost = matches!(link.phase, LinkPhase::Reconnecting | LinkPhase::Offline);
    Ok(all.into_iter().filter_map(|(ts, ms)| if ts < link.since { Some((ts, ms)) } else { lost.then_some((ts, None)) }).collect())
}

/// Выполнить команду. Остальное (окно, диалоги, журнал ошибок) молча ничего не делает.
pub async fn invoke(cmd: &str, _args: JsValue) -> Result<JsValue, JsValue> {
    Ok(match cmd {
        "get_state" => state::current(),
        "get_latency" => to_js(&latency()?),
        "get_events" => to_js(&data::events(now())),
        "get_stats" => to_js(&if param("notraffic").is_some() { Stats::default() } else { data::stats(now()) }),
        // настоящих значков в обычном браузере нет; скрипт снимков может подложить свои в window.__icons
        "get_app_icons" => {
            let icons = get(&js_sys::global(), "__icons");
            if icons.is_null() || icons.is_undefined() { object([]).into() } else { icons }
        }
        "get_installed_apps" => INSTALLED.with_borrow(|i| i.clone().into()),
        _ => JsValue::UNDEFINED,
    })
}
