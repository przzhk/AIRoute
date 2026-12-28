//! Чистая часть переменных окружения: команды launchctl, помеченный блок PATH в `~/.zprofile`, `/etc/paths`.

const BEGIN: &str = "# >>> AIRoute PATH >>>";
const END: &str = "# <<< AIRoute PATH <<<";

pub fn check_name(name: &str) -> Result<(), String> {
    match !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        true => Ok(()),
        false => Err(format!("недопустимое имя переменной окружения: {name}")),
    }
}

pub fn get_args(name: &str) -> Vec<String> {
    vec!["getenv".into(), name.into()]
}

/// Пустое значение launchd не отличить от отсутствия, поэтому оно удаляет переменную.
pub fn set_args(name: &str, v: Option<&str>) -> Vec<String> {
    match v.filter(|v| !v.is_empty()) {
        Some(v) => vec!["setenv".into(), name.into(), v.into()],
        None => vec!["unsetenv".into(), name.into()],
    }
}

/// `launchctl getenv` печатает значение и перевод строки, для отсутствующей — ничего.
pub fn parse_getenv(out: &str) -> Option<String> {
    let v = out.strip_suffix('\n').unwrap_or(out);
    (!v.is_empty()).then(|| v.to_string())
}

/// Где в тексте лежит наш блок целиком, вместе с переводом строки после него.
fn block(text: &str) -> Result<Option<std::ops::Range<usize>>, String> {
    let mut at = 0;
    let mut start = None;
    for line in text.split_inclusive('\n') {
        match (line.trim_end(), start) {
            (BEGIN, None) => start = Some(at),
            (END, Some(from)) => return Ok(Some(from..at + line.len())),
            _ => {}
        }
        at += line.len();
    }
    match start {
        // без конца блока непонятно, где кончается наше и начинается чужое
        Some(_) => Err("в ~/.zprofile испорчен блок AIRoute: нет закрывающей строки".into()),
        None => Ok(None),
    }
}

fn quote(v: &str) -> String {
    v.chars().flat_map(|c| matches!(c, '\\' | '"' | '$' | '`').then_some('\\').into_iter().chain([c])).collect()
}

fn unquote(v: &str) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' { chars.next().unwrap_or(c) } else { c });
    }
    out
}

/// Папки из нашего блока; "" — блока нет.
pub fn read_path(text: &str) -> Result<String, String> {
    let Some(range) = block(text)? else { return Ok(String::new()) };
    let found = text[range].lines().find_map(|l| l.strip_prefix("export PATH=\"").and_then(|l| l.strip_suffix(":$PATH\"")));
    found.map(unquote).ok_or_else(|| "в ~/.zprofile блок AIRoute изменён вручную".into())
}

/// Текст с блоком для `v` (пустое убирает блок). Всё остальное остаётся байт в байт.
pub fn write_path(text: &str, v: &str) -> Result<String, String> {
    if v.contains(['\n', '\r', '\0']) {
        return Err("в PATH не может быть перевода строки".into());
    }
    let ours = match v.is_empty() {
        true => String::new(),
        false => format!("{BEGIN}\nexport PATH=\"{}:$PATH\"\n{END}\n", quote(v)),
    };
    let mut out = text.to_string();
    match block(text)? {
        Some(range) => out.replace_range(range, &ours),
        None if ours.is_empty() => {}
        None => {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&ours);
        }
    }
    Ok(out)
}

/// Содержимое `/etc/paths` и файлов `/etc/paths.d` (в порядке имён) одной строкой, без повторов.
pub fn join_paths(files: &[String]) -> String {
    let mut seen: Vec<&str> = vec![];
    for line in files.iter().flat_map(|f| f.lines()).map(str::trim) {
        if !line.is_empty() && !line.starts_with('#') && !seen.contains(&line) {
            seen.push(line);
        }
    }
    seen.join(":")
}
