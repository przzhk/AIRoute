//! Новый пароль для сервера: его переписывают от руки, и он проходит правила о классах знаков.

/// Без похожих друг на друга: l, o, I, O, 0, 1.
const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Четыре группы по пять знаков через дефис. `random` — случайные байты системы.
pub fn generate(mut random: impl FnMut() -> u8) -> String {
    // хвост байтов, не кратный длине алфавита, отбрасывается: иначе первые буквы выпадали бы чаще
    let fair = 256 - 256 % ALPHABET.len();
    loop {
        let picked: Vec<u8> = std::iter::repeat_with(&mut random)
            .filter(|&byte| usize::from(byte) < fair)
            .map(|byte| ALPHABET[usize::from(byte) % ALPHABET.len()])
            .take(20)
            .collect();
        let has = |class: fn(&u8) -> bool| picked.iter().any(class);
        if has(u8::is_ascii_lowercase) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_digit) {
            return picked.chunks(5).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-");
        }
    }
}

/// Случайный пароль из криптографического источника окна.
pub fn random() -> Option<String> {
    let mut pool = [0u8; 256];
    leptos::prelude::window().crypto().ok()?.get_random_values_with_u8_array(&mut pool).ok()?;
    let mut bytes = pool.into_iter().cycle();
    Some(generate(move || bytes.next().unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::generate;

    #[test]
    fn every_class_and_no_look_alikes() {
        let mut next = 0u8;
        let password = generate(move || {
            next = next.wrapping_add(37);
            next
        });
        assert_eq!(password.len(), 23);
        assert_eq!(password.split('-').map(str::len).collect::<Vec<_>>(), [5; 4]);
        assert!(password.chars().any(|c| c.is_ascii_digit()));
        assert!(password.chars().any(|c| c.is_ascii_uppercase()));
        assert!(!password.contains(['l', 'o', 'I', 'O', '0', '1']));
    }
}
