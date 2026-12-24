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

/// Что программа поняла из набранного: части прокси с названиями или причина, почему не вышло.
pub type Seen = Result<Vec<(&'static str, String)>, String>;

/// «http://login:•••@203.0.113.10:8080» по частям. Пароль не показывается.
fn parts_of(display: &str) -> Vec<(&'static str, String)> {
    let (scheme, rest) = display.split_once("://").unwrap_or(("", display));
    let (auth, address) = rest.rsplit_once('@').map_or(("", rest), |(auth, address)| (auth, address));
    let (host, port) = address.rsplit_once(':').unwrap_or((address, ""));
    let user = auth.split(':').next().unwrap_or_default();
    [("Тип", scheme.to_uppercase()), ("Адрес", host.into()), ("Порт", port.into()), ("Логин", user.into())]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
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

/// Вызывать в теле компонента.
pub fn use_proxy_draft() -> ProxyDraft {
    let manual = RwSignal::new(false);
    let line = RwSignal::new(String::new());
    let fields = RwSignal::new(ProxyParts::default());
    let parsed = RwSignal::new(None::<(String, Seen)>);
    let raw = Memo::new(move |_| if manual.get() { fields.with(ProxyParts::join) } else { line.with(|l| l.trim().to_string()) });
    let seen = Memo::new(move |_| raw.with(|raw| parsed.with(|p| p.as_ref().filter(|(of, _)| of == raw).map(|(_, seen)| seen.clone()))));
    let ok = Memo::new(move |_| seen.with(|s| matches!(s, Some(Ok(_)))));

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
                    Ok(proxy) => Ok(parts_of(&proxy.display)),
                    Err(e) => Err(capitalize(&e)),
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

#[cfg(test)]
mod tests {
    use super::parts_of;

    #[test]
    fn a_proxy_is_read_part_by_part() {
        let read = |display| parts_of(display).into_iter().map(|(_, value)| value).collect::<Vec<_>>();
        assert_eq!(read("http://login:•••@203.0.113.10:8080"), ["HTTP", "203.0.113.10", "8080", "login"]);
        assert_eq!(read("vless://nl.example.net:443"), ["VLESS", "nl.example.net", "443"]);
        assert_eq!(read("socks5://[2001:db8::1]:1080"), ["SOCKS5", "[2001:db8::1]", "1080"]);
    }
}
