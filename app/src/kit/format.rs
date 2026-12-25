//! Числа, время и названия словами.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    // в js-sys метод of не ловит исключение, а на незнакомый код Intl бросает RangeError
    #[wasm_bindgen(js_namespace = Intl)]
    type DisplayNames;
    #[wasm_bindgen(constructor, js_namespace = Intl)]
    fn new(locales: &str, options: &JsValue) -> DisplayNames;
    #[wasm_bindgen(method, catch)]
    fn of(this: &DisplayNames, code: &str) -> Result<Option<String>, JsValue>;
}

thread_local! {
    // создаётся один раз: это заметно дороже самого перевода
    static REGIONS: DisplayNames = {
        let options = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&options, &"type".into(), &"region".into());
        DisplayNames::new("ru", &options)
    };
}

/// Название страны по коду; незнакомый код остаётся как есть.
pub fn country_name(code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    REGIONS.with(|regions| regions.of(&code.to_uppercase())).ok().flatten().unwrap_or_else(|| code.into())
}

pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Мбит/с; десятые важны только у медленной связи.
pub fn fmt_speed(mbit: f64) -> String {
    let digits = usize::from(mbit < 10.0);
    format!("{mbit:.digits$}").replace('.', ",")
}

pub fn fmt_bytes(n: u64) -> String {
    if n < 1024 {
        return format!("{n} Б");
    }
    let mut value = n as f64 / 1024.0;
    let mut units = ["КБ", "МБ", "ГБ", "ТБ"].into_iter().peekable();
    let mut unit = units.next().unwrap_or_default();
    while value >= 1024.0 && units.peek().is_some() {
        value /= 1024.0;
        unit = units.next().unwrap_or_default();
    }
    let digits = usize::from(value < 10.0);
    format!("{value:.digits$} {unit}").replace('.', ",")
}

/// «Claude», «Claude и ChatGPT», «Claude, ChatGPT и Cursor».
pub fn list_text<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().into(),
        [head @ .., last] => format!("{} и {}", head.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", "), last.as_ref()),
    }
}

/// «1 ч 02 мин», «4 мин», «3 д 4 ч». Секунды не показываются: число не мельтешит.
pub fn format_uptime(seconds: i64) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "меньше минуты".into(),
        (0, 0, m) => format!("{m} мин"),
        (0, h, m) => format!("{h} ч {m:02} мин"),
        (d, h, _) => format!("{d} д {h} ч"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_keep_one_digit_only_while_small() {
        let shown = [0, 1023, 1024, 10 * 1024, 1_048_576, 61_000_000, 5 << 40, 5000 << 40].map(fmt_bytes);
        assert_eq!(shown, ["0 Б", "1023 Б", "1,0 КБ", "10 КБ", "1,0 МБ", "58 МБ", "5,0 ТБ", "5000 ТБ"]);
    }

    #[test]
    fn lists_read_as_a_sentence() {
        assert_eq!(list_text::<&str>(&[]), "");
        assert_eq!(list_text(&["Claude"]), "Claude");
        assert_eq!(list_text(&["Claude", "ChatGPT"]), "Claude и ChatGPT");
        assert_eq!(list_text(&["Claude", "ChatGPT", "Cursor"]), "Claude, ChatGPT и Cursor");
    }

    #[test]
    fn numbers_as_people_write_them() {
        assert_eq!((fmt_speed(48.3), fmt_speed(4.26)), ("48".into(), "4,3".into()));
        let times = [5, 240, 3725, 360_000].map(format_uptime);
        assert_eq!(times, ["меньше минуты", "4 мин", "1 ч 02 мин", "4 д 4 ч"]);
        assert_eq!(capitalize("связь"), "Связь");
    }
}
