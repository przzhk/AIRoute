//! Замер скорости по кнопке: идёт один на окно, результат помнится между запусками вместе с прокси, через который измерен.

use super::Toasts;
use crate::ipc::api;
use crate::kit::dom::{remember, remembered};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

const KEY: &str = "speed";

#[derive(Clone, Copy)]
pub struct Speed {
    /// Прокси и Мбит/с.
    last: RwSignal<Option<(String, f64)>>,
    pub measuring: RwSignal<bool>,
    toasts: Toasts,
}

impl Speed {
    pub(super) fn new(toasts: Toasts) -> Speed {
        let last = remembered(KEY).and_then(|saved| read(&saved));
        Speed { last: RwSignal::new(last), measuring: RwSignal::new(false), toasts }
    }

    /// Последний замер, если он сделан через этот прокси.
    pub fn of(self, proxy: Option<&str>) -> Option<f64> {
        self.last.with(|last| through(last.as_ref(), proxy))
    }

    pub fn measure(self, proxy: String) {
        self.measuring.set(true);
        spawn_local(async move {
            match api::run_speed().await {
                Ok(mbit) => {
                    remember(KEY, &format!("{proxy}\t{mbit}"));
                    self.last.set(Some((proxy, mbit)));
                }
                Err(e) => self.toasts.error(e),
            }
            self.measuring.set(false);
        });
    }
}

/// Прежние версии помнили одно число: чьё оно, неизвестно, и оно не показывается.
fn read(saved: &str) -> Option<(String, f64)> {
    let (proxy, mbit) = saved.split_once('\t')?;
    Some((proxy.to_string(), mbit.parse().ok()?))
}

fn through(last: Option<&(String, f64)>, proxy: Option<&str>) -> Option<f64> {
    last.filter(|(id, _)| Some(id.as_str()) == proxy).map(|&(_, mbit)| mbit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_is_shown_only_for_the_proxy_it_was_measured_through() {
        let last = read("p1\t48.5");
        assert_eq!(through(last.as_ref(), Some("p1")), Some(48.5));
        assert_eq!(through(last.as_ref(), Some("p2")), None);
        assert_eq!(through(last.as_ref(), None), None);
        assert_eq!(read("48.5"), None);
    }
}
