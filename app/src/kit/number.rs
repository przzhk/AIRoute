//! Целое число из поля ввода.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounded {
    pub value: u32,
    /// false — пришлось подгонять к границам.
    pub in_range: bool,
}

/// None, если это не число.
pub fn parse_bounded(text: &str, min: u32, max: u32) -> Option<Bounded> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // цифр может быть больше, чем вмещает число: это тоже «больше верхней границы»
    let n = text.parse::<u32>().ok();
    let value = n.map_or(max, |n| n.clamp(min, max));
    Some(Bounded { value, in_range: n == Some(value) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_number_is_fitted_into_bounds_and_says_so() {
        let parsed = |text| parse_bounded(text, 1, 1440).map(|p| (p.value, p.in_range));
        assert_eq!(parsed(" 15 "), Some((15, true)));
        assert_eq!(parsed("0"), Some((1, false)));
        assert_eq!(parsed("9000"), Some((1440, false)));
        assert_eq!(parsed("99999999999999999999"), Some((1440, false)));
        for bad in ["", "abc", "1.5", "-3", "1e3", "+5"] {
            assert_eq!(parsed(bad), None, "{bad}");
        }
    }
}
