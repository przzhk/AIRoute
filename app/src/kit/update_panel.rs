//! Что показывает панель обновлений. Без DOM, чтобы проверяться отдельно.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStep {
    Never,
    Latest,
    Checking,
    Uncheckable,
    Available,
    Downloading,
    Installing,
    Failed,
}

#[derive(Clone, Copy, Debug)]
pub struct UpdateFacts {
    /// Есть ли новая версия.
    pub found: bool,
    /// Нажали «Обновить», и программа ещё не ответила.
    pub installing: bool,
    /// Сколько скачано; None, если хода ещё нет или сервер не назвал размер.
    pub percent: Option<u8>,
    /// Установить не удалось.
    pub failed: bool,
    pub checking: bool,
    pub check_failed: bool,
    pub offline: bool,
    /// Проверка хоть раз удавалась.
    pub checked: bool,
}

pub fn update_step(f: UpdateFacts) -> UpdateStep {
    if f.found {
        return match f.percent {
            Some(100..) => UpdateStep::Installing,
            Some(_) => UpdateStep::Downloading,
            None if f.installing => UpdateStep::Downloading,
            None if f.failed => UpdateStep::Failed,
            None => UpdateStep::Available,
        };
    }
    if f.checking {
        UpdateStep::Checking
    } else if f.check_failed || f.offline {
        UpdateStep::Uncheckable
    } else if f.checked {
        UpdateStep::Latest
    } else {
        UpdateStep::Never
    }
}

/// «Что нового» построчно: без заголовков, значков списка и ссылки на все изменения.
pub fn note_lines(notes: Option<&str>) -> Vec<String> {
    notes
        .unwrap_or_default()
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.to_lowercase().contains("full changelog"))
        .map(|line| without_bullet(line).replace("**", "").replace('`', ""))
        .collect()
}

/// Значок списка — это «-», «*» или «•», после которого пробел.
fn without_bullet(line: &str) -> &str {
    match line.strip_prefix(['-', '*', '•']) {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_update_panel_shows() {
        use UpdateStep::*;
        let base = UpdateFacts {
            found: false,
            installing: false,
            percent: None,
            failed: false,
            checking: false,
            check_failed: false,
            offline: false,
            checked: true,
        };
        assert_eq!(update_step(base), Latest);
        assert_eq!(update_step(UpdateFacts { checked: false, ..base }), Never);
        assert_eq!(update_step(UpdateFacts { checking: true, ..base }), Checking);
        assert_eq!(update_step(UpdateFacts { offline: true, ..base }), Uncheckable);
        assert_eq!(update_step(UpdateFacts { check_failed: true, ..base }), Uncheckable);
        let found = UpdateFacts { found: true, ..base };
        assert_eq!(update_step(found), Available);
        assert_eq!(update_step(UpdateFacts { installing: true, ..found }), Downloading);
        assert_eq!(update_step(UpdateFacts { installing: true, percent: Some(40), ..found }), Downloading);
        assert_eq!(update_step(UpdateFacts { installing: true, percent: Some(100), ..found }), Installing);
        assert_eq!(update_step(UpdateFacts { failed: true, ..found }), Failed);
    }

    #[test]
    fn release_notes_line_by_line() {
        let notes = "## Что нового\r\n\r\n- **Первое**\n* второе\nтретье\n**Full Changelog**: https://example.com";
        assert_eq!(note_lines(Some(notes)), ["Первое", "второе", "третье"]);
        assert!(note_lines(None).is_empty());
    }
}
