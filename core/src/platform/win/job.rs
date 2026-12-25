//! Свои помощники (sing-box) не переживают AIRoute: все они в одном объекте заданий.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

/// Привязывает свой дочерний процесс к жизни AIRoute: не станет её (сбой, диспетчер задач, установщик) — Windows
/// закроет и его. Только для помощников вроде sing-box: сторож и программы пользователя должны её пережить.
pub fn end_with_us(child: &std::process::Child) -> Result<(), String> {
    // один на всю жизнь программы; описатель не наследуется, поэтому закрывается только вместе с AIRoute
    static JOB: OnceLock<windows::core::Result<OwnedHandle>> = OnceLock::new();
    let job = JOB.get_or_init(kill_on_close_job).as_ref().map_err(|e| e.to_string())?;
    // SAFETY: оба описателя открыты до конца вызова
    unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle())) }.map_err(|e| e.to_string())
}

fn kill_on_close_job() -> windows::core::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: новый описатель сразу получает владельца, размер настроек передан вместе с ними
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0);
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )?;
        Ok(job)
    }
}
