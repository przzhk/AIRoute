//! .env Codex: прокси для ChatGPT и Codex, чей внутренний codex.exe не читает PAC.
//!
//! Строки пользователя не меняются и никуда не копируются (в них бывают ключи): свои строки AIRoute дописывает
//! после них — действует последнее присвоение — и помечает «# AIRoute»; снять значит убрать помеченные.
//! Строки разбираются так же, как в dotenvy 0.15, которым файл читает Codex: иначе текст внутри многострочного
//! значения в кавычках сошёл бы за присвоение, а дописанное в конец могло бы в такое значение попасть.

use crate::owned::Store;
use crate::platform;
use std::io::Write;
use std::path::PathBuf;

const MARK: &str = " # AIRoute";
/// Пустышка на первой строке файла с BOM: эту строку Codex пропускает.
const FILLER: &str = "# AIRoute";
/// Первая строка файла, которого до AIRoute не было. Кавычек здесь быть не должно.
const CREATED: &str = "# AIRoute: файл создан программой и уберётся вместе с её строками";
/// Вместо чужих значений: в них бывает пароль, а всё, что отдаёт get, может попасть в учёт.
const FOREIGN: &str = "<задано пользователем>";

pub struct DotenvStore {
    pub path: PathBuf,
}

#[derive(Clone, Copy)]
enum State {
    Complete,
    Escape,
    Strong,
    StrongEscape,
    Weak,
    WeakEscape,
    Space,
    Comment,
}

/// Состояние после очередной строки файла: кончилось ли на ней значение (eval_end_state из dotenvy).
fn scan(mut state: State, line: &str) -> State {
    use State::*;
    for c in line.chars() {
        state = match (state, c) {
            (Space, '#') => return Comment,
            (Space | Complete, '\\') => Escape,
            (Space | Complete, '"') => Weak,
            (Space | Complete, '\'') => Strong,
            (Complete, c) if c.is_whitespace() && c != '\n' && c != '\r' => Space,
            (Space | Complete | Escape | Comment, _) => Complete,
            (Weak, '\\') => WeakEscape,
            (Weak, '"') => Complete,
            (Weak | WeakEscape, _) => Weak,
            (Strong, '\\') => StrongEscape,
            (Strong, '\'') => Complete,
            (Strong | StrongEscape, _) => Strong,
        };
    }
    state
}

/// Имя и значение присвоения, как их увидит Codex; None — пустая строка, комментарий или негодная строка.
fn assignment(line: &str) -> Option<(&str, &str)> {
    fn name(s: &str) -> Option<(&str, &str)> {
        if !s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return None;
        }
        let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.')).unwrap_or(s.len());
        Some((&s[..end], s[end..].trim_start()))
    }
    let (mut key, mut rest) = name(line.trim_start())?;
    if key == "export" && !rest.starts_with('=') {
        (key, rest) = name(rest)?;
    }
    let raw = rest.strip_prefix('=')?.trim();
    // значение без кавычек и хвостового комментария — столько, сколько нужно для сравнения с нашим
    let value = match raw.chars().next() {
        Some(q @ ('"' | '\'')) => raw[1..].split(q).next().unwrap_or(""),
        _ => raw.split_whitespace().next().filter(|v| !v.starts_with('#')).unwrap_or(""),
    };
    Some((key, value))
}

/// Значение строки с пометкой AIRoute для этого ключа.
fn marked<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let line = line.trim_end();
    if line.contains('\n') || !line.ends_with(MARK) {
        return None;
    }
    assignment(line).filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

/// Разобранный файл: логические строки вместе с переводами строк.
struct Env {
    bom: bool,
    lines: Vec<String>,
    /// Файл кончается внутри кавычек: дописанное в конец стало бы частью значения.
    open: bool,
}

impl Env {
    fn parse(text: &str) -> Env {
        let (bom, body) = match text.strip_prefix('\u{feff}') {
            Some(body) => (true, body),
            None => (false, text),
        };
        let (mut lines, mut line, mut state) = (Vec::new(), String::new(), State::Complete);
        for physical in body.split_inclusive('\n') {
            // из-за BOM первую строку dotenvy комментарием не считает и ищет в ней кавычки
            let comment = line.is_empty() && !(bom && lines.is_empty()) && physical.trim_start().starts_with('#');
            line.push_str(physical);
            state = if comment { State::Complete } else { scan(state, physical) };
            if matches!(state, State::Complete | State::Comment) {
                lines.push(std::mem::take(&mut line));
                state = State::Complete;
            }
        }
        let open = matches!(state, State::Strong | State::StrongEscape | State::Weak | State::WeakEscape);
        if !line.is_empty() {
            lines.push(line);
        }
        Env { bom, lines, open }
    }

    fn text(&self) -> String {
        let bom = if self.bom { "\u{feff}" } else { "" };
        format!("{bom}{}", self.lines.concat())
    }

    fn ours(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|l| marked(l, key))
    }

    /// Последнее присвоение ключа, чьё бы оно ни было: номер строки и значение. Имена в Windows без учёта регистра.
    fn winner(&self, key: &str) -> Option<(usize, &str)> {
        // первую строку файла с BOM Codex пропускает
        let seen = self.lines.iter().enumerate().skip(usize::from(self.bom));
        seen.rev().find_map(|(i, l)| assignment(l).filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| (i, v)))
    }

    fn newline(&self) -> &'static str {
        if self.lines.iter().any(|l| l.contains("\r\n")) || !self.lines.iter().any(|l| l.contains('\n')) {
            "\r\n"
        } else {
            "\n"
        }
    }

    fn remove(&mut self, i: usize) {
        let removed = self.lines.remove(i);
        // убрали последнюю строку без перевода: его не было у файла и до нас
        if !removed.ends_with('\n') && i == self.lines.len() {
            if let Some(last) = self.lines.last_mut() {
                if last.pop() == Some('\n') && last.ends_with('\r') {
                    last.pop();
                }
            }
        }
    }

    /// Дописывает строку, сохраняя переводы строк и то, кончается ли ими файл.
    fn append(&mut self, line: String) {
        let nl = self.newline();
        if self.bom && self.lines.is_empty() {
            self.lines.push(format!("{FILLER}{nl}"));
        }
        let bare = self.lines.last().is_some_and(|l| !l.ends_with('\n'));
        if let Some(last) = self.lines.last_mut().filter(|_| bare) {
            last.push_str(nl);
        }
        self.lines.push(if bare { line } else { line + nl });
    }

    /// Ставит нашу строку так, чтобы действовала она, или убирает её. false — дописать некуда.
    fn put(&mut self, key: &str, value: Option<&str>) -> bool {
        // в помеченной строке адрес заменили на свой — она больше не наша и остаётся пользователю
        for l in &mut self.lines {
            if marked(l, key).is_some_and(|v| !is_ours(v)) {
                if let Some(at) = l.rfind(MARK) {
                    l.replace_range(at..at + MARK.len(), "");
                }
            }
        }
        let found: Vec<usize> = (0..self.lines.len()).filter(|&i| marked(&self.lines[i], key).is_some()).collect();
        let line = value.map(|v| format!("{key}={v}{MARK}"));
        match (line, found.as_slice()) {
            // наша строка и так последняя для ключа: меняется на месте
            (Some(line), &[i]) if self.winner(key).is_some_and(|(at, _)| at == i) => {
                let old = &self.lines[i];
                let end = old[old.trim_end_matches(['\r', '\n']).len()..].to_string();
                self.lines[i] = line + &end;
            }
            (line, _) => {
                for &i in found.iter().rev() {
                    self.remove(i);
                }
                if let Some(line) = line {
                    if self.open {
                        return false;
                    }
                    self.append(line);
                }
            }
        }
        if self.bom && self.lines.first().is_some_and(|l| l.trim_end().ends_with(MARK) && assignment(l).is_some()) {
            let nl = self.newline();
            self.lines.insert(0, format!("{FILLER}{nl}"));
        }
        // от нашего осталась одна пустышка
        if self.bom && self.lines.len() == 1 && self.lines[0].trim_end() == FILLER {
            self.lines.clear();
        }
        true
    }
}

impl DotenvStore {
    /// None — файла нет. Ошибки называют только путь и причину: содержимое в них не попадает.
    fn read(&self) -> Result<Option<String>, String> {
        let path = self.path.display();
        match std::fs::read(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("не удалось прочитать {path}: {e}")),
            Ok(b) => String::from_utf8(b).map(Some).map_err(|_| format!("{path} не в кодировке UTF-8, поэтому не трогаю его")),
        }
    }

    /// Атомарно и с прежними правами доступа. Папку не создаёт: без .codex Codex на компьютере нет.
    fn write(&self, body: &str) -> Result<(), String> {
        // ссылку на файл (dotfiles) не подменяем обычным файлом
        let path = std::fs::canonicalize(&self.path).unwrap_or_else(|_| self.path.clone());
        let tmp = path.with_extension(format!("airoute{}", std::process::id()));
        let written = std::fs::File::create(&tmp).and_then(|mut f| {
            f.write_all(body.as_bytes())?;
            f.sync_all()
        });
        written.and_then(|()| platform::replace_file(&tmp, &path)).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("не удалось записать {}: {e}", self.path.display())
        })
    }
}

/// Похоже на значение, которое ставит AIRoute: адрес релея без пароля или список исключений.
fn is_ours(value: &str) -> bool {
    let port = value.strip_prefix("http://127.0.0.1:");
    value == crate::config::NO_PROXY_LIST || port.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Значение в учёте: наши адреса как есть, всё остальное без подробностей.
fn shown(value: &str) -> String {
    if is_ours(value) { value } else { FOREIGN }.to_string()
}

impl Store for DotenvStore {
    fn ns(&self) -> String {
        "codex_env".into()
    }

    /// Пока своей строки нет, значения нет: чужие строки AIRoute не касаются. Есть — то, что действует.
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        let Some(text) = self.read()? else { return Ok(None) };
        let env = Env::parse(&text);
        Ok(env.ours(key).map(|_| env.winner(key).map_or_else(|| FOREIGN.into(), |(_, v)| shown(v))))
    }

    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
        let old = self.read()?;
        if old.is_none() && v.is_none() {
            return Ok(());
        }
        let mut env = Env::parse(old.as_deref().unwrap_or(""));
        if old.is_none() {
            env.lines.push(format!("{CREATED}\r\n"));
        }
        if !env.put(key, v) {
            return Err(format!("в {} не закрыта кавычка — поправьте файл вручную", self.path.display()));
        }
        let text = env.text();
        if !env.bom && text.trim_end() == CREATED {
            std::fs::remove_file(&self.path).map_err(|e| format!("не удалось удалить {}: {e}", self.path.display()))
        } else if old.as_ref() == Some(&text) {
            Ok(())
        } else {
            self.write(&text)
        }
    }

    /// Чужие строки не менялись, поэтому вернуть прежнее — значит убрать свою.
    fn restore_value(&self, _original: Option<String>, _cur: Option<&str>, _applied: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    /// Наше, пока в помеченной строке то, что ставил AIRoute, — даже если пользователь переопределил ключ ниже.
    fn owns(&self, key: &str, _cur: Option<&str>, applied: &str) -> bool {
        matches!(self.read(), Ok(Some(text)) if Env::parse(&text).ours(key) == Some(applied))
    }
}
