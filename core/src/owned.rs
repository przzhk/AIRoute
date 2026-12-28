//! Учёт настроек, которые поменял AIRoute.
//!
//! Для каждого параметра (переменная окружения, поле в settings.json, системный прокси Windows)
//! запоминаем, что было до AIRoute и что поставил он сам. Это позволяет:
//! - не трогать параметры, которыми AIRoute не управлял (чужие локальные прокси остаются как есть);
//! - при выключении вернуть исходное значение, различая «не было», «пусто» и «было значение»;
//! - не затирать правки пользователя: если значение поменяли после AIRoute, оно остаётся.
//!
//! Записи хранятся в owned.json в папке программы. Файл пишется атомарно и до изменения системы,
//! поэтому после аварийного завершения при следующем запуске исходные значения известны.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Хранилище одного вида настроек (реестр, JSON-файл, WinINet и т. п.).
pub trait Store {
    /// Пространство имён в учёте, например "env" или "claude".
    fn ns(&self) -> String;
    /// Текущее значение: None — параметра нет.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    /// Записать значение; None — удалить параметр.
    fn set(&self, key: &str, v: Option<&str>) -> Result<(), String>;
    /// Для составных параметров сохраняем независимые изменения пользователя.
    fn restore_value(&self, original: Option<String>, _cur: Option<&str>, _applied: &str) -> Result<Option<String>, String> {
        Ok(original)
    }
    /// Принадлежит ли текущее значение AIRoute (совпадает с тем, что он поставил).
    fn owns(&self, _key: &str, cur: Option<&str>, applied: &str) -> bool {
        cur == Some(applied)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Entry {
    /// Исходное значение (зашифровано средствами Windows). None — параметра не было.
    original: Option<String>,
    /// Что поставил AIRoute. Это наши же адреса, не секрет, поэтому лежит открыто: чьё значение стоит в системе,
    /// должно быть видно и тогда, когда Windows разучилась расшифровывать (пароль сбросили, профиль перенесли).
    applied: String,
    /// Предыдущее подтверждённое значение до завершения смены порта/URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<String>,
}

impl Entry {
    /// В системе уже стоит `want`, и запись это знает: менять нечего ни там, ни в учёте.
    fn settled(&self, cur: Option<&str>, want: &str) -> Result<bool, String> {
        // зашифрованное прежними версиями один раз переписывается открытым
        if self.previous.is_some() || cur != Some(want) || crate::platform::is_protected(&self.applied) || unprotect_checked(&self.applied)? != want {
            return Ok(false);
        }
        // нечитаемое исходное значение — ошибка сейчас, а не только при выключении
        if let Some(original) = &self.original {
            unprotect_checked(original)?;
        }
        Ok(true)
    }

    fn matching(&self, s: &dyn Store, key: &str, cur: Option<&str>) -> Result<Option<String>, String> {
        for encrypted in self.previous.iter().chain(std::iter::once(&self.applied)) {
            let value = unprotect_checked(encrypted)?;
            if s.owns(key, cur, &value) {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, Entry>,
}

/// Что произошло при снятии параметра.
#[derive(Debug, PartialEq, Eq)]
pub enum Released {
    /// AIRoute этим параметром не управлял — ничего не трогали.
    NotOurs,
    /// Исходное значение возвращено.
    Restored,
    /// Пользователь поменял значение сам — его значение оставлено.
    KeptUserValue,
}

static BOOK_LOCK: Mutex<()> = Mutex::new(());

pub struct Ledger {
    path: PathBuf,
}

impl Ledger {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Ledger { path: path.into() }
    }

    /// Учёт в папке программы.
    pub fn standard() -> Self {
        Ledger::at(crate::config::app_dir().join("owned.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn read(&self) -> Result<Book, String> {
        match std::fs::read(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Book::default()),
            Err(e) => Err(format!("не удалось прочитать {}: {e}", self.path.display())),
            Ok(b) => serde_json::from_slice(&b).map_err(|e| {
                let place = if cfg!(target_os = "macos") {
                    "в macOS: Системные настройки → Сеть → служба → Подробнее → Прокси"
                } else {
                    "в Windows: Параметры → Сеть и Интернет → Прокси"
                };
                format!(
                    "{} повреждён ({e}). AIRoute не будет менять настройки, пока файл не исправлен или не удалён. Перед удалением \
                     выключите сценарий настройки прокси {place}.",
                    self.path.display()
                )
            }),
        }
    }

    fn write(&self, b: &Book) -> Result<(), String> {
        write_atomic(&self.path, &serde_json::to_vec_pretty(b).map_err(|e| e.to_string())?)?;
        // проверяем, что записанное читается
        let back = self.read()?;
        if back.entries != b.entries {
            return Err(format!("{} записан с ошибкой", self.path.display()));
        }
        Ok(())
    }

    /// Есть ли запись о параметре.
    pub fn has(&self, s: &dyn Store, key: &str) -> Result<bool, String> {
        let _g = crate::lock(&BOOK_LOCK);
        Ok(self.read()?.entries.contains_key(&full_key(s, key)))
    }

    /// Ставит значение AIRoute. Перед первым изменением запоминает исходное.
    pub fn apply(&self, s: &dyn Store, key: &str, want: &str) -> Result<(), String> {
        self.apply_protected(s, key, want, crate::platform::try_protect)
    }

    fn apply_protected(&self, s: &dyn Store, key: &str, want: &str,
                       protect: fn(&str) -> Result<String, String>) -> Result<(), String> {
        let _g = crate::lock(&BOOK_LOCK);
        let fk = full_key(s, key);
        let mut book = self.read()?;
        let cur = s.get(key)?;
        // новое шифрование дало бы тот же смысл другими байтами — файл не переписываем
        if let Some(e) = book.entries.get(&fk) {
            if e.settled(cur.as_deref(), want)? {
                return Ok(());
            }
        }
        let mut original = cur.clone();
        let mut previous = None;
        if let Some(e) = book.entries.get(&fk) {
            if let Some(old) = e.matching(s, key, cur.as_deref())? {
                let saved = e.original.as_deref().map(unprotect_checked).transpose()?;
                original = s.restore_value(saved, cur.as_deref(), &old)?;
                if old != want {
                    previous = Some(old);
                }
            }
        }
        let entry = Entry {
            original: original.as_deref().map(protect).transpose()?,
            applied: want.to_string(),
            previous,
        };
        // После сбоя WinINet мог оставить как старое, так и новое значение.
        // До подтверждения записи оба варианта восстанавливаются после перезапуска.
        book.entries.insert(fk.clone(), entry);
        self.write(&book)?;
        if cur.as_deref() != Some(want) {
            s.set(key, Some(want))?;
            if s.get(key)?.as_deref() != Some(want) {
                return Err(format!("Не удалось подтвердить изменение {key}"));
            }
        }
        if let Some(e) = book.entries.get_mut(&fk) {
            if e.previous.take().is_some() {
                self.write(&book)?;
            }
        }
        Ok(())
    }

    /// Снимает значение AIRoute: возвращает исходное, если текущее всё ещё поставлено AIRoute.
    /// Запись из учёта удаляется только после успешного восстановления.
    pub fn release(&self, s: &dyn Store, key: &str) -> Result<Released, String> {
        let _g = crate::lock(&BOOK_LOCK);
        let fk = full_key(s, key);
        let mut book = self.read()?;
        let Some(e) = book.entries.get(&fk).cloned() else { return Ok(Released::NotOurs) };
        let cur = s.get(key)?;
        let res = if let Some(applied) = e.matching(s, key, cur.as_deref())? {
            let original = match &e.original {
                Some(p) => Some(unprotect_checked(p)?),
                None => None,
            };
            let original = s.restore_value(original, cur.as_deref(), &applied)?;
            if cur != original {
                s.set(key, original.as_deref())?;
                if s.get(key)? != original {
                    return Err(format!("Не удалось подтвердить восстановление {key}"));
                }
            }
            Released::Restored
        } else {
            Released::KeptUserValue
        };
        book.entries.remove(&fk);
        self.write(&book)?;
        Ok(res)
    }

    /// Исходное значение из учёта (для показа и проверок).
    pub fn original(&self, s: &dyn Store, key: &str) -> Result<Option<Option<String>>, String> {
        let _g = crate::lock(&BOOK_LOCK);
        let book = self.read()?;
        match book.entries.get(&full_key(s, key)) {
            None => Ok(None),
            Some(e) => Ok(Some(match &e.original {
                Some(p) => Some(unprotect_checked(p)?),
                None => None,
            })),
        }
    }

    /// Ставит запись об исходном значении, не меняя систему (перенос из старых версий).
    pub fn adopt(&self, s: &dyn Store, key: &str, original: Option<&str>, applied: &str) -> Result<(), String> {
        let _g = crate::lock(&BOOK_LOCK);
        let fk = full_key(s, key);
        let mut book = self.read()?;
        if book.entries.contains_key(&fk) {
            return Ok(());
        }
        book.entries.insert(fk, Entry { original: original.map(crate::platform::try_protect).transpose()?, applied: applied.to_string(), previous: None });
        self.write(&book)
    }

    /// Что AIRoute поставил последним; None — этим параметром он не управляет.
    pub fn applied(&self, s: &dyn Store, key: &str) -> Result<Option<String>, String> {
        let _g = crate::lock(&BOOK_LOCK);
        self.read()?.entries.get(&full_key(s, key)).map(|e| unprotect_checked(&e.applied)).transpose()
    }

    /// Все записи в виде «пространство:ключ».
    pub fn entries(&self) -> Result<Vec<String>, String> {
        let _g = crate::lock(&BOOK_LOCK);
        Ok(self.read()?.entries.into_keys().collect())
    }

    /// Ключи одного хранилища, по которым есть запись.
    pub fn keys(&self, s: &dyn Store) -> Result<Vec<String>, String> {
        let prefix = full_key(s, "");
        Ok(self.entries()?.iter().filter_map(|k| k.strip_prefix(&prefix).map(String::from)).collect())
    }

    /// Забывает запись, не трогая систему: возвращать значение больше некуда.
    pub fn forget(&self, s: &dyn Store, key: &str) -> Result<(), String> {
        let _g = crate::lock(&BOOK_LOCK);
        let mut book = self.read()?;
        match book.entries.remove(&full_key(s, key)) {
            Some(_) => self.write(&book),
            None => Ok(()),
        }
    }
}

fn full_key(s: &dyn Store, key: &str) -> String {
    format!("{}:{key}", s.ns())
}

fn unprotect_checked(p: &str) -> Result<String, String> {
    let v = crate::platform::unprotect(p);
    if v.is_empty() && crate::platform::is_protected(p) {
        return Err("не удалось расшифровать сохранённое исходное значение".into());
    }
    Ok(v)
}

/// Запись в файл настроек другой программы: атомарно, с прежними правами доступа и атрибутами. Ссылка на файл
/// (dotfiles) остаётся ссылкой. Папку не создаёт.
pub fn write_foreign(path: &Path, data: &[u8]) -> Result<(), String> {
    // canonicalize не проходит по ссылке на ещё не созданный файл, поэтому такую читаем сами
    let real = std::fs::canonicalize(path)
        .or_else(|_| std::fs::read_link(path).map(|to| path.parent().map_or_else(|| to.clone(), |d| d.join(&to))))
        .unwrap_or_else(|_| path.to_path_buf());
    let tmp = real.with_extension(format!("airoute{}", std::process::id()));
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(data)?;
        f.sync_all()
    });
    written.and_then(|()| crate::platform::replace_file(&tmp, &real)).map_err(|e| {
        // прежнего файла нет — новое содержимое осталось только здесь
        if real.exists() {
            let _ = std::fs::remove_file(&tmp);
        }
        format!("не удалось записать {}: {e}", path.display())
    })
}

/// Атомарная запись своего файла: временный файл, сброс на диск, переименование.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("не удалось создать {}: {e}", d.display()))?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let res = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("не удалось записать {}: {e}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
pub mod mem {
    use super::Store;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Хранилище в памяти для тестов; умеет имитировать отказ записи.
    #[derive(Default)]
    pub struct MemStore {
        pub ns: String,
        pub vals: Mutex<HashMap<String, String>>,
        pub fail_set: Mutex<bool>,
    }
    impl MemStore {
        pub fn new(ns: &str) -> Self {
            MemStore { ns: ns.into(), ..Default::default() }
        }
        pub fn put(&self, k: &str, v: Option<&str>) {
            let mut m = self.vals.lock().unwrap();
            match v {
                Some(v) => m.insert(k.into(), v.into()),
                None => m.remove(k),
            };
        }
        pub fn val(&self, k: &str) -> Option<String> {
            self.vals.lock().unwrap().get(k).cloned()
        }
    }
    impl Store for MemStore {
        fn ns(&self) -> String {
            self.ns.clone()
        }
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.val(key))
        }
        fn set(&self, key: &str, v: Option<&str>) -> Result<(), String> {
            if *self.fail_set.lock().unwrap() {
                return Err("запись запрещена".into());
            }
            self.put(key, v);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mem::MemStore;
    use super::*;

    fn ledger() -> (tempfile::TempDir, Ledger) {
        let d = tempfile::tempdir().unwrap();
        let l = Ledger::at(d.path().join("owned.json"));
        (d, l)
    }

    #[test]
    fn untouched_without_apply() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("HTTP_PROXY", Some("http://127.0.0.1:7890"));
        assert_eq!(l.release(&s, "HTTP_PROXY").unwrap(), Released::NotOurs);
        assert_eq!(s.val("HTTP_PROXY").as_deref(), Some("http://127.0.0.1:7890"));
        assert!(!l.path().exists(), "учёт не создаётся без изменений");
    }

    #[test]
    fn restores_existing_absent_and_empty() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("A", Some("http://corp:3128"));
        s.put("B", Some(""));
        for k in ["A", "B", "C"] {
            l.apply(&s, k, "http://127.0.0.1:18765").unwrap();
            assert_eq!(s.val(k).as_deref(), Some("http://127.0.0.1:18765"));
        }
        for k in ["A", "B", "C"] {
            assert_eq!(l.release(&s, k).unwrap(), Released::Restored);
        }
        assert_eq!(s.val("A").as_deref(), Some("http://corp:3128"));
        assert_eq!(s.val("B").as_deref(), Some(""));
        assert_eq!(s.val("C"), None);
    }

    #[test]
    fn on_on_off_and_port_change_keep_original() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        l.apply(&s, "A", "http://127.0.0.1:1").unwrap();
        l.apply(&s, "A", "http://127.0.0.1:1").unwrap();
        l.apply(&s, "A", "http://127.0.0.1:2").unwrap();
        assert_eq!(s.val("A").as_deref(), Some("http://127.0.0.1:2"));
        // перезапуск программы — новый объект учёта с тем же файлом
        let l2 = Ledger::at(l.path());
        assert_eq!(l2.release(&s, "A").unwrap(), Released::Restored);
        assert_eq!(s.val("A").as_deref(), Some("orig"));
        // повторное выключение ничего не меняет
        assert_eq!(l2.release(&s, "A").unwrap(), Released::NotOurs);
        assert_eq!(s.val("A").as_deref(), Some("orig"));
    }

    #[test]
    fn user_change_is_kept() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        l.apply(&s, "A", "ours").unwrap();
        s.put("A", Some("user-new"));
        assert_eq!(l.release(&s, "A").unwrap(), Released::KeptUserValue);
        assert_eq!(s.val("A").as_deref(), Some("user-new"));
    }

    #[test]
    fn user_change_while_on_becomes_new_original() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        l.apply(&s, "A", "ours:1").unwrap();
        s.put("A", Some("user-new"));
        l.apply(&s, "A", "ours:2").unwrap(); // повторное применение, например после смены порта
        assert_eq!(s.val("A").as_deref(), Some("ours:2"));
        l.release(&s, "A").unwrap();
        assert_eq!(s.val("A").as_deref(), Some("user-new"));
    }

    #[test]
    fn failed_protection_preserves_ledger_and_system() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("key", Some("secret"));
        let fail = |_: &str| Err("DPAPI error".to_string());
        assert!(l.apply_protected(&s, "key", "B", fail).is_err());
        assert!(!l.path().exists());
        assert_eq!(s.val("key").as_deref(), Some("secret"));
        l.apply(&s, "key", "B").unwrap();
        let before = std::fs::read(l.path()).unwrap();
        assert!(l.apply_protected(&s, "key", "C", fail).is_err());
        assert_eq!(before, std::fs::read(l.path()).unwrap());
        assert_eq!(s.val("key").as_deref(), Some("B"));
    }

    #[test]
    fn interrupted_reapply_recovers_both_outcomes_after_restart() {
        for actual in ["B", "C"] {
            let (_d, l) = ledger();
            let s = MemStore::new("env");
            s.put("key", Some("A"));
            l.apply(&s, "key", "B").unwrap();
            *s.fail_set.lock().unwrap() = true;
            assert!(l.apply(&s, "key", "C").is_err());
            *s.fail_set.lock().unwrap() = false;
            s.put("key", Some(actual));
            let reopened = Ledger::at(l.path());
            assert_eq!(reopened.release(&s, "key").unwrap(), Released::Restored);
            assert_eq!(s.val("key").as_deref(), Some("A"));
        }
    }

    #[test]
    fn failed_ledger_write_leaves_system_untouched() {
        let d = tempfile::tempdir().unwrap();
        // путь, где вместо папки лежит файл — записать учёт невозможно
        let blocker = d.path().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let l = Ledger::at(blocker.join("owned.json"));
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        assert!(l.apply(&s, "A", "ours").is_err());
        assert_eq!(s.val("A").as_deref(), Some("orig"));
    }

    #[test]
    fn failed_restore_keeps_record_and_can_retry() {
        let (_d, l) = ledger();
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        l.apply(&s, "A", "ours").unwrap();
        *s.fail_set.lock().unwrap() = true;
        assert!(l.release(&s, "A").is_err());
        assert!(l.has(&s, "A").unwrap(), "запись остаётся для повторной попытки");
        *s.fail_set.lock().unwrap() = false;
        assert_eq!(l.release(&s, "A").unwrap(), Released::Restored);
        assert_eq!(s.val("A").as_deref(), Some("orig"));
    }

    #[test]
    fn corrupted_ledger_blocks_changes() {
        let (_d, l) = ledger();
        std::fs::write(l.path(), b"{not json").unwrap();
        let s = MemStore::new("env");
        s.put("A", Some("orig"));
        let e = l.apply(&s, "A", "ours").unwrap_err();
        assert!(e.contains("повреждён"), "{e}");
        assert_eq!(s.val("A").as_deref(), Some("orig"));
        assert!(l.release(&s, "A").is_err());
        assert_eq!(std::fs::read(l.path()).unwrap(), b"{not json", "повреждённый файл не перезаписан");
    }

    #[test]
    fn namespaces_do_not_mix() {
        let (_d, l) = ledger();
        let a = MemStore::new("env");
        let b = MemStore::new("claude");
        a.put("X", Some("a-orig"));
        b.put("X", Some("b-orig"));
        l.apply(&a, "X", "ours").unwrap();
        assert_eq!(l.release(&b, "X").unwrap(), Released::NotOurs);
        assert_eq!(b.val("X").as_deref(), Some("b-orig"));
        l.release(&a, "X").unwrap();
        assert_eq!(a.val("X").as_deref(), Some("a-orig"));
    }
}
