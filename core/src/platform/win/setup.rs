//! То, что нужно для установки программ: подпись скачанного файла, свободное место, дерево процессов установщика.

use super::util::wide;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

/// Кем подписан файл (Authenticode), если подпись цела и ведёт к доверенному корню. Проверяется без обращений
/// в сеть: иначе Windows пошла бы за списками отзыва мимо прокси.
pub fn file_signer(path: &Path) -> Result<String, String> {
    let file_path = wide(&path.to_string_lossy());
    let mut file = WINTRUST_FILE_INFO { cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32, pcwszFilePath: PCWSTR(file_path.as_ptr()), ..Default::default() };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // окна проверка не показывает: INVALID_HANDLE_VALUE значит «без диалогов»
    let window = HWND(HANDLE(-1isize as *mut _).0);
    // SAFETY: структуры и путь живут до вызова с CLOSE, который освобождает состояние проверки
    unsafe {
        let status = WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        let signer = if status == 0 { signer_name(data.hWVTStateData) } else { Err(format!("подпись не прошла проверку (0x{:08X})", status as u32)) };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(window, &mut action, (&raw mut data).cast());
        signer
    }
}

/// # Safety
/// `state` — состояние успешной проверки WinVerifyTrust, ещё не закрытое.
unsafe fn signer_name(state: HANDLE) -> Result<String, String> {
    const UNKNOWN: &str = "не удалось узнать, кем подписан файл";
    let provider = WTHelperProvDataFromStateData(state);
    if provider.is_null() {
        return Err(UNKNOWN.into());
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
    if signer.is_null() {
        return Err(UNKNOWN.into());
    }
    let cert = WTHelperGetProvCertFromChain(signer, 0);
    if cert.is_null() || (*cert).pCert.is_null() {
        return Err(UNKNOWN.into());
    }
    let mut name = [0u16; 256];
    let length = CertGetNameStringW((*cert).pCert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name));
    Ok(String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]))
}

/// Свободное для этого пользователя место на диске папки. None — Windows не ответила.
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = wide(&dir.to_string_lossy());
    let mut free = 0u64;
    // SAFETY: строка живёт до конца вызова, число пишется в локальную переменную
    unsafe { GetDiskFreeSpaceExW(PCWSTR(dir.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Завершает процесс вместе со всеми, кого он запустил: установщик не должен жить после отмены.
pub fn kill_tree(pid: u32) {
    let system = std::env::var_os("SystemRoot").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let mut command = std::process::Command::new(system.join("System32").join("taskkill.exe"));
    command.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    super::launch::hide_console(&mut command);
    let _ = command.status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_and_absent_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.exe", "a.ps1"] {
            let file = dir.path().join(name);
            std::fs::write(&file, "Write-Output 1").unwrap();
            assert!(file_signer(&file).is_err(), "{name}");
        }
        assert!(file_signer(&dir.path().join("нет.exe")).is_err());
        assert!(free_space(dir.path()).is_some_and(|b| b > 0));
    }

    /// Настоящая подпись: AIROUTE_SIGNED_FILE — путь к подписанному файлу, AIROUTE_SIGNER — кем. Файл только читается.
    #[test]
    #[ignore = "нужен скачанный подписанный файл: AIROUTE_SIGNED_FILE и AIROUTE_SIGNER"]
    fn signer_of_a_real_file() {
        let file = std::env::var("AIROUTE_SIGNED_FILE").expect("AIROUTE_SIGNED_FILE");
        assert_eq!(file_signer(Path::new(&file)), Ok(std::env::var("AIROUTE_SIGNER").expect("AIROUTE_SIGNER")));
    }
}
