use crate::ipc::api;
use crate::kit::format::capitalize;
use leptos::prelude::*;
use std::time::Duration;
use wasm_bindgen_futures::spawn_local;

/// Прокси по полям.
#[derive(Clone, Debug, PartialEq)]
pub struct ProxyParts {
    /// http, https или socks5.
    pub scheme: &'static str,
    pub host: String,
    pub port: String,
    pub user: String,
    pub pass: String,
}

impl Default for ProxyParts {
    fn default() -> Self {
        ProxyParts { scheme: "http", host: String::new(), port: String::new(), user: String::new(), pass: String::new() }
    }
}

impl ProxyParts {
    /// Одной строкой; пустая, пока нет адреса или порта.
    fn join(&self) -> String {
        let (host, port) = (self.host.trim(), self.port.trim());
        if host.is_empty() || port.is_empty() {
            return String::new();
        }
        let encode = |s: &str| String::from(js_sys::encode_uri_component(s));
        let auth = if self.user.is_empty() { String::new() } else { format!("{}:{}@", encode(&self.user), encode(&self.pass)) };
        format!("{}://{auth}{host}:{port}", self.scheme)
    }
}

/// Что программа поняла из набранного.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub ok: bool,
    pub text: String,
}

/// Черновик прокси: одной строкой или по полям. Разбирает и проверяет строку сама программа.
#[derive(Clone, Copy)]
pub struct ProxyDraft {
    pub manual: RwSignal<bool>,
    pub line: RwSignal<String>,
    pub fields: RwSignal<ProxyParts>,
    /// Что получит программа; пустая, пока набрано не всё.
    pub raw: Memo<String>,
    /// Разбор именно этой строки; None, пока программа не ответила.
    pub seen: Memo<Option<Seen>>,
    /// Разобрано и подходит: можно сохранять.
    pub ok: Memo<bool>,
}

impl ProxyDraft {
    pub fn reset(self) {
        self.line.set(String::new());
        self.fields.set(ProxyParts::default());
    }
}

/// Вызывать в теле компонента.
pub fn use_proxy_draft() -> ProxyDraft {
    let manual = RwSignal::new(false);
    let line = RwSignal::new(String::new());
    let fields = RwSignal::new(ProxyParts::default());
    let parsed = RwSignal::new(None::<(String, Seen)>);
    let raw = Memo::new(move |_| if manual.get() { fields.with(ProxyParts::join) } else { line.with(|l| l.trim().to_string()) });
    let seen = Memo::new(move |_| raw.with(|raw| parsed.with(|p| p.as_ref().filter(|(of, _)| of == raw).map(|(_, seen)| seen.clone()))));
    let ok = Memo::new(move |_| seen.with(|s| s.as_ref().is_some_and(|s| s.ok)));

    // ждём паузы в наборе, чтобы не разбирать каждую букву
    let pause = StoredValue::new(None::<TimeoutHandle>);
    let stop = move || {
        if let Some(timer) = pause.try_update_value(Option::take).flatten() {
            timer.clear();
        }
    };
    Effect::new(move |_| {
        let next = raw.get();
        stop();
        if next.is_empty() {
            parsed.set(None);
            return;
        }
        let ask = move || {
            spawn_local(async move {
                let answer = match api::parse_proxy(next.clone()).await {
                    Ok(proxy) => Seen { ok: true, text: format!("Распознано: {}", proxy.display) },
                    Err(e) => Seen { ok: false, text: capitalize(&e) },
                };
                // пока программа разбирала, могли набрать другое
                if raw.try_with_untracked(|now| *now == next) == Some(true) {
                    parsed.set(Some((next, answer)));
                }
            });
        };
        pause.set_value(set_timeout_with_handle(ask, Duration::from_millis(200)).ok());
    });
    on_cleanup(stop);

    ProxyDraft { manual, line, fields, raw, seen, ok }
}
