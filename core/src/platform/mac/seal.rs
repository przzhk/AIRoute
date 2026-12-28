//! Чистая часть секретов: AES-256-GCM с переданным ключом.

use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};

pub const KEY_LEN: usize = 32;
const AAD: &[u8] = b"airoute";

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).map_err(|_| "macOS не дала случайные числа")?;
    Ok(bytes)
}

pub fn new_key() -> Result<[u8; KEY_LEN], String> {
    random()
}

fn cipher(key: &[u8; KEY_LEN]) -> Result<LessSafeKey, String> {
    UnboundKey::new(&AES_256_GCM, key).map(LessSafeKey::new).map_err(|_| "ключ шифрования не годится".into())
}

/// Метка + base64(случайное число ‖ шифртекст ‖ отпечаток).
pub fn seal(prefix: &str, key: &[u8; KEY_LEN], text: &str) -> Result<String, String> {
    let nonce: [u8; NONCE_LEN] = random()?;
    let mut data = text.as_bytes().to_vec();
    cipher(key)?
        .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(AAD), &mut data)
        .map_err(|_| "не удалось зашифровать")?;
    Ok(format!("{prefix}{}", STANDARD.encode([&nonce[..], &data].concat())))
}

/// None — чужой ключ, порча или запись другой системы.
pub fn open(prefix: &str, key: &[u8; KEY_LEN], sealed: &str) -> Option<String> {
    let bytes = STANDARD.decode(sealed.strip_prefix(prefix)?).ok()?;
    let (nonce, data) = bytes.split_at_checked(NONCE_LEN)?;
    let mut data = data.to_vec();
    let open = cipher(key).ok()?.open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(AAD), &mut data).ok()?;
    String::from_utf8(open.to_vec()).ok()
}
