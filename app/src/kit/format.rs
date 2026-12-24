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

/// Мбит/с с одним знаком после запятой.
pub fn fmt_speed(mbit: f64) -> String {
    format!("{mbit:.1}").replace('.', ",")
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
    format!("{value:.digits$} {unit}")
}

/// «Claude», «Claude и ChatGPT», «Claude, ChatGPT и Cursor».
pub fn list_text<S: AsRef<str>>(items: &[S]) -> String {
    match items {
        [] => String::new(),
        [one] => one.as_ref().into(),
        [head @ .., last] => format!("{} и {}", head.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", "), last.as_ref()),
    }
}

pub fn format_uptime(seconds: i64) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// Оценка задержки: класс цвета и слово. None — замеров ещё не было, Some(None) — связи нет.
pub fn quality(ms: Option<Option<u64>>) -> (&'static str, &'static str) {
    match ms {
        None => ("st-idle", "измеряю"),
        Some(None) => ("st-fail", "нет связи"),
        Some(Some(ms)) if ms < 250 => ("st-on", "отлично"),
        Some(Some(ms)) if ms < 600 => ("st-idle", "нормально"),
        Some(Some(_)) => ("st-direct", "медленно"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_keep_one_digit_only_while_small() {
        let shown = [0, 1023, 1024, 10 * 1024, 1_048_576, 61_000_000, 5 << 40, 5000 << 40].map(fmt_bytes);
        assert_eq!(shown, ["0 Б", "1023 Б", "1.0 КБ", "10 КБ", "1.0 МБ", "58 МБ", "5.0 ТБ", "5000 ТБ"]);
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
        assert_eq!(fmt_speed(48.3), "48,3");
        assert_eq!(format_uptime(3725), "01:02:05");
        assert_eq!(format_uptime(360_000), "100:00:00");
        assert_eq!(capitalize("связь"), "Связь");
    }
}
