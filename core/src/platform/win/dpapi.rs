//! DPAPI: пароли в config.json и исходные значения в owned.json хранятся зашифрованными.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use windows::core::{Owned, PCWSTR};
use windows::Win32::Foundation::HLOCAL;
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

fn blob(data: &mut [u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_mut_ptr() }
}

/// Копирует ответ DPAPI и освобождает его память.
///
/// # Safety
/// `out` только что заполнен удачным вызовом DPAPI.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let _memory = Owned::new(HLOCAL(out.pbData.cast()));
    std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec()
}

/// Ошибка Windows в том же виде, что и остальные системные ошибки программы.
fn os_error(e: windows::core::Error) -> std::io::Error {
    let code = e.code().0;
    std::io::Error::from_raw_os_error(if code as u32 >> 16 == 0x8007 { code & 0xFFFF } else { code })
}

pub fn try_protect(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    let mut data = s.as_bytes().to_vec();
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: вход живёт до конца вызова, выход освобождает take
    unsafe {
        CryptProtectData(&blob(&mut data), PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            .map_err(|e| format!("Windows не защитила данные DPAPI: {}", os_error(e)))?;
        Ok(format!("dpapi:{}", STANDARD.encode(take(out))))
    }
}

/// Расшифровывает «dpapi:…», остальные строки возвращает как есть. Не расшифровалось — пустая строка.
pub fn unprotect(s: &str) -> String {
    let Some(b64) = s.strip_prefix("dpapi:") else { return s.to_string() };
    let Ok(mut data) = STANDARD.decode(b64) else { return String::new() };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: вход живёт до конца вызова, выход освобождает take
    unsafe {
        match CryptUnprotectData(&blob(&mut data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) {
            Ok(()) => String::from_utf8_lossy(&take(out)).into_owned(),
            Err(_) => String::new(),
        }
    }
}
