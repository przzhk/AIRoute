//! Ключ в Связке ключей, значения под AES-GCM из ring (WP2).

/// Пустая строка остаётся пустой, иначе — с меткой `PROTECTED_PREFIX`. Без Связки — ошибка, не открытый текст.
pub fn try_protect(s: &str) -> Result<String, String> {
    todo!("WP2")
}
/// Записи без метки проходят как есть; "" при неудаче.
pub fn unprotect(s: &str) -> String {
    todo!("WP2")
}
