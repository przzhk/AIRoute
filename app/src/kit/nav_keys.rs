//! Клавиши меню разделов.

/// Куда переводит фокус клавиша в меню из count пунктов; None, если клавиша не наша.
pub fn nav_step(key: &str, index: usize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        "ArrowRight" => Some((index + 1) % count),
        "ArrowLeft" => Some((index + count - 1) % count),
        "Home" => Some(0),
        "End" => Some(count - 1),
        _ => None,
    }
}

/// Нажатие клавиши: то из KeyboardEvent, что нужно для сочетаний.
#[derive(Clone, Copy, Debug)]
pub struct Press<'a> {
    pub code: &'a str,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

/// Ctrl+1 … Ctrl+count открывают разделы; отвечает номером раздела с нуля.
pub fn section_shortcut(press: Press, count: usize) -> Option<usize> {
    let Press { code, ctrl, alt, shift, meta } = press;
    if !ctrl || alt || shift || meta {
        return None;
    }
    let digit = code.strip_prefix("Digit").or_else(|| code.strip_prefix("Numpad"))?;
    match digit.as_bytes() {
        [n @ b'1'..=b'9'] => Some(usize::from(n - b'1')).filter(|n| *n < count),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_walk_the_menu_in_a_circle() {
        assert_eq!(nav_step("ArrowRight", 4, 5), Some(0));
        assert_eq!(nav_step("ArrowLeft", 0, 5), Some(4));
        assert_eq!(nav_step("End", 1, 5), Some(4));
        assert_eq!(nav_step("Home", 3, 5), Some(0));
        assert_eq!(nav_step("Enter", 3, 5), None);
        assert_eq!(nav_step("Home", 0, 0), None);
    }

    #[test]
    fn sections_open_only_by_ctrl_and_a_digit() {
        let press = |code| Press { code, ctrl: true, alt: false, shift: false, meta: false };
        assert_eq!(section_shortcut(press("Digit1"), 4), Some(0));
        assert_eq!(section_shortcut(press("Numpad4"), 4), Some(3));
        assert_eq!(section_shortcut(press("Digit5"), 4), None);
        assert_eq!(section_shortcut(Press { ctrl: false, ..press("Digit1") }, 4), None);
        assert_eq!(section_shortcut(Press { alt: true, ..press("Digit1") }, 4), None);
    }
}
