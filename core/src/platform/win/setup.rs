//! То, что нужно для установки программ: подпись скачанного файла, свободное место, дерево процессов установщика,
//! запуск с правами администратора.

use super::util::wide;
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2,
    WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenElevationType, TokenElevationTypeDefault, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS,
    TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::Threading::{GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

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

/// Даст ли вопрос Windows права этому же пользователю. Обычной учётной записи пришлось бы ввести пароль другого
/// человека, и программа встала бы ему.
pub fn elevates_as_self() -> bool {
    unsafe fn read<T: Default>(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<T> {
        let mut value = T::default();
        let mut size = 0;
        GetTokenInformation(token, class, Some((&raw mut value).cast()), std::mem::size_of::<T>() as u32, &mut size).ok()?;
        Some(value)
    }
    // SAFETY: токен свой, закрывается здесь же; размеры соответствуют запрошенным структурам
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        // Full и Limited — администратор; Default бывает и у него, когда UAC выключен: тогда токен уже с правами
        let answer = match read::<TOKEN_ELEVATION_TYPE>(token, TokenElevationType) {
            Some(kind) if kind == TokenElevationTypeDefault => read::<TOKEN_ELEVATION>(token, TokenElevation).is_some_and(|e| e.TokenIsElevated != 0),
            kind => kind.is_some(),
        };
        let _ = CloseHandle(token);
        answer
    }
}

/// Запускает программу с правами администратора (Windows спросит разрешение) и ждёт её конца; возвращает код выхода.
/// Отказ в этом вопросе — ошибка ERROR_CANCELLED (1223). Ждать долго: вызывать в своём потоке.
pub fn run_elevated(program: &Path, args: &[String], dir: &Path) -> std::io::Result<u32> {
    let (file, folder, verb) = (wide(&program.to_string_lossy()), wide(&dir.to_string_lossy()), wide("runas"));
    let parameters = wide(&command_line(args)?);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: строки живут до конца вызовов; описатель процесса закрывается здесь же
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        ShellExecuteExW(&mut info).map_err(win32_error)?;
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0;
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        read.map_err(win32_error)?;
        Ok(code)
    }
}

/// Код Win32 из самой ошибки: windows-rs прячет его в младших битах HRESULT, а GetLastError к этому времени
/// уже могли затереть.
fn win32_error(error: windows::core::Error) -> std::io::Error {
    std::io::Error::from_raw_os_error(error.code().0 & 0xFFFF)
}

/// Аргументы одной строкой. Кавычек внутри быть не может: экранировать их тут не нужно никому.
fn command_line(args: &[String]) -> std::io::Result<String> {
    if args.iter().any(|a| a.contains('"') || a.ends_with('\\')) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" "))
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

    #[test]
    fn a_refused_question_keeps_its_code() {
        let refused = windows::core::Error::from(windows::core::HRESULT::from_win32(1223));
        assert_eq!(win32_error(refused).raw_os_error(), Some(1223));
    }

    #[test]
    fn arguments_become_one_line_without_quotes_inside() {
        let line = |args: &[&str]| command_line(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(line(&["-NoProfile", "-Command", "a; b 'c d'"]).unwrap(), r#"-NoProfile -Command "a; b 'c d'""#);
        assert!(line(&[r#"x" & calc"#]).is_err());
        assert!(line(&[r"C:\dir\"]).is_err());
    }

    /// Настоящая подпись: AIROUTE_SIGNED_FILE — путь к подписанному файлу, AIROUTE_SIGNER — кем. Файл только читается.
    #[test]
    #[ignore = "нужен скачанный подписанный файл: AIROUTE_SIGNED_FILE и AIROUTE_SIGNER"]
    fn signer_of_a_real_file() {
        let file = std::env::var("AIROUTE_SIGNED_FILE").expect("AIROUTE_SIGNED_FILE");
        assert_eq!(file_signer(Path::new(&file)), Ok(std::env::var("AIROUTE_SIGNER").expect("AIROUTE_SIGNER")));
    }
}
