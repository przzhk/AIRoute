//! Правка одного поля верхнего уровня в JSON с комментариями. Весь остальной текст остаётся байт в байт:
//! комментарии, отступы, порядок полей и висячие запятые пользователя.

use std::ops::Range;

struct Member {
    /// Имя вместе с кавычками.
    key: Range<usize>,
    value: Range<usize>,
    comma: Option<usize>,
    /// Перед именем стоит комментарий «//»: перенос строки после него убирать нельзя.
    after_line_comment: bool,
}

struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

/// Записывает поле (значение — готовый текст JSON) или убирает его (None).
/// None в ответе — текст не похож на объект JSON.
pub(crate) fn set_field(src: &str, key: &str, value: Option<&str>) -> Option<String> {
    match value {
        Some(v) => write(src, key, v),
        None => {
            let mut text = src.to_string();
            while let Some(shorter) = remove(&text, key)? {
                text = shorter;
            }
            Some(text)
        }
    }
}

fn write(src: &str, key: &str, value: &str) -> Option<String> {
    let object = parse(src)?;
    let mut out = src.to_string();
    // из одинаковых полей действует последнее
    if let Some(m) = object.members.iter().rfind(|m| named(src, m, key)) {
        out.replace_range(m.value.clone(), value);
        return Some(out);
    }
    let last = object.members.last();
    let trailing_comma = last.is_some_and(|m| m.comma.is_some());
    let body = &src[object.open + 1..object.close];
    let newline = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let (before, after) = match object.members.first() {
        _ if body.contains('\n') => (format!("{newline}{}", indent(src, &object)), ""),
        Some(first) => (src[object.open + 1..first.key.start].chars().take_while(|c| c.is_whitespace()).collect(), ""),
        None => (format!("{newline}  "), newline),
    };
    let name = serde_json::Value::from(key);
    let comma = if trailing_comma { "," } else { "" };
    let end = object.open + 1 + body.trim_end().len();
    out.insert_str(end, &format!("{before}{name}: {value}{comma}{after}"));
    if let Some(m) = last.filter(|_| !trailing_comma) {
        out.insert(m.value.end, ',');
    }
    Some(out)
}

/// Отступ первого поля, которое стоит на своей строке.
fn indent<'a>(src: &'a str, object: &Object) -> &'a str {
    let own_line = |m: &Member| {
        let line = src[..m.key.start].rfind('\n')? + 1;
        let lead = &src[line..m.key.start];
        (line > object.open && lead.trim().is_empty()).then_some(lead)
    };
    object.members.iter().find_map(own_line).unwrap_or("  ")
}

/// Убирает одно поле с этим именем. Внутри None — такого поля нет.
fn remove(src: &str, key: &str) -> Option<Option<String>> {
    let object = parse(src)?;
    let Some(i) = object.members.iter().rposition(|m| named(src, m, key)) else { return Some(None) };
    let m = &object.members[i];
    let mut start = m.key.start;
    // у последнего поля без своей запятой лишней становится запятая перед ним
    let (mut end, extra) = match m.comma {
        Some(comma) => (comma + 1, None),
        None => (m.value.end, i.checked_sub(1).and_then(|p| object.members[p].comma)),
    };
    // комментарий между значением и запятой остаётся
    let kept = m.comma.map_or("", |comma| &src[m.value.end..comma]).trim();
    let rest = src[end..].trim_start_matches([' ', '\t']);
    let lead = src[..start].trim_end().len();
    let ends_line = rest.starts_with(['\r', '\n']);
    let closes = src.len() - rest.len() == object.close;
    if kept.is_empty() && (ends_line || closes && !m.after_line_comment) {
        start = lead;
    } else if !closes {
        end = src.len() - rest.len();
    }
    let mut out = src.to_string();
    out.replace_range(start..end, kept);
    if let Some(comma) = extra {
        out.remove(comma);
    }
    Some(Some(out))
}

fn named(src: &str, m: &Member, key: &str) -> bool {
    serde_json::from_str::<String>(&src[m.key.clone()]).is_ok_and(|name| name == key)
}

fn parse(src: &str) -> Option<Object> {
    let b = src.as_bytes();
    let start = src.len() - src.trim_start_matches('\u{feff}').len();
    let (open, _) = skip_blank(b, start);
    if b.get(open) != Some(&b'{') {
        return None;
    }
    let mut members: Vec<Member> = vec![];
    let mut i = open + 1;
    loop {
        let (key, after_line_comment) = skip_blank(b, i);
        if b.get(key)? == &b'}' {
            return Some(Object { open, close: key, members });
        }
        let key = key..skip_string(b, key)?;
        let (colon, _) = skip_blank(b, key.end);
        if b.get(colon)? != &b':' {
            return None;
        }
        let (value, _) = skip_blank(b, colon + 1);
        let value = value..skip_value(b, value)?;
        let (next, _) = skip_blank(b, value.end);
        let comma = (b.get(next)? == &b',').then_some(next);
        i = comma.map_or(next, |c| c + 1);
        if comma.is_none() && b[next] != b'}' {
            return None;
        }
        members.push(Member { key, value, comma, after_line_comment });
    }
}

/// Пропускает пробелы и комментарии. Второе — был ли последним комментарий до конца строки.
fn skip_blank(b: &[u8], mut i: usize) -> (usize, bool) {
    let mut line_comment = false;
    loop {
        match b.get(i..).unwrap_or_default() {
            [c, ..] if c.is_ascii_whitespace() => i += 1,
            [b'/', b'/', ..] => {
                line_comment = true;
                i += b[i..].iter().position(|&c| c == b'\n').unwrap_or(b.len() - i);
            }
            [b'/', b'*', rest @ ..] => {
                line_comment = false;
                i += 2 + rest.windows(2).position(|w| w == b"*/").map_or(rest.len(), |n| n + 2);
            }
            _ => return (i, line_comment),
        }
    }
}

/// Конец строки в кавычках, которая начинается в i.
fn skip_string(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i)? != &b'"' {
        return None;
    }
    let mut i = i + 1;
    loop {
        match b.get(i)? {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
}

/// Конец значения, которое начинается в i.
fn skip_value(b: &[u8], start: usize) -> Option<usize> {
    let (mut i, mut depth) = (start, 0usize);
    loop {
        match b.get(i)? {
            b'"' => i = skip_string(b, i)?,
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' if depth > 0 => {
                depth -= 1;
                i += 1;
            }
            // внутри скобок: разделители, пробелы и комментарии
            _ if depth > 0 => i = skip_blank(b, i).0.max(i + 1),
            // число, true, false или null
            _ => {
                let len = b[i..].iter().take_while(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)).count();
                return (len > 0).then_some(i + len);
            }
        }
        if depth == 0 {
            return Some(i);
        }
    }
}
