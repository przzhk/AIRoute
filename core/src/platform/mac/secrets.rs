//! Ключ в Связке ключей, значения под AES-GCM из ring (WP2).

#[path = "seal.rs"]
mod logic;

use crate::lock;
use crate::platform::{is_protected, PROTECTED_PREFIX};
use logic::KEY_LEN;
use security_framework::os::macos::keychain::SecKeychain;
use security_framework::passwords::get_generic_password;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SERVICE: &str = "app.airoute";
const ACCOUNT: &str = "secrets-key";
// Security/SecBase.h
const NOT_FOUND: i32 = -25300;
const DUPLICATE: i32 = -25299;

enum Known {
    Nothing,
    Key([u8; KEY_LEN]),
    /// Отказ помним недолго: иначе каждый секрет настроек поднимал бы своё окно Связки.
    Refused(Instant, String),
}

static KEY: Mutex<Known> = Mutex::new(Known::Nothing);

fn refused(e: security_framework::base::Error) -> String {
    format!("Связка ключей не отдала ключ AIRoute (ошибка {})", e.code())
}

fn stored() -> Result<Option<[u8; KEY_LEN]>, String> {
    match get_generic_password(SERVICE, ACCOUNT) {
        // чужую запись не переписываем: ею могли зашифровать настройки
        Ok(bytes) => bytes.try_into().map(Some).map_err(|_| "ключ AIRoute в Связке ключей повреждён".to_string()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(refused(e)),
    }
}

/// Добавление без замены: при гонке двух запусков остаётся первый ключ.
fn create() -> Result<[u8; KEY_LEN], String> {
    let key = logic::new_key()?;
    match SecKeychain::default().and_then(|k| k.add_generic_password(SERVICE, ACCOUNT, &key)) {
        Ok(()) => Ok(key),
        Err(e) if e.code() == DUPLICATE => stored()?.ok_or_else(|| refused(e)),
        Err(e) => Err(refused(e)),
    }
}

fn key(may_create: bool) -> Result<[u8; KEY_LEN], String> {
    let mut known = lock(&KEY);
    match &*known {
        Known::Key(key) => return Ok(*key),
        Known::Refused(at, why) if at.elapsed() < Duration::from_secs(30) => return Err(why.clone()),
        _ => {}
    }
    let found = stored().and_then(|found| match found {
        Some(key) => Ok(Some(key)),
        None if may_create => create().map(Some),
        None => Ok(None),
    });
    match found {
        Ok(Some(key)) => {
            *known = Known::Key(key);
            Ok(key)
        }
        Ok(None) => Err("ключа AIRoute в Связке ключей нет".into()),
        Err(why) => {
            *known = Known::Refused(Instant::now(), why.clone());
            Err(why)
        }
    }
}

/// Пустая строка остаётся пустой, иначе — с меткой `PROTECTED_PREFIX`. Без Связки — ошибка, не открытый текст.
pub fn try_protect(s: &str) -> Result<String, String> {
    if s.is_empty() {
        return Ok(String::new());
    }
    logic::seal(PROTECTED_PREFIX, &key(true)?, s)
}

/// Записи без метки проходят как есть; "" при неудаче.
pub fn unprotect(s: &str) -> String {
    if !is_protected(s) {
        return s.to_string();
    }
    key(false).ok().and_then(|key| logic::open(PROTECTED_PREFIX, &key, s)).unwrap_or_default()
}
