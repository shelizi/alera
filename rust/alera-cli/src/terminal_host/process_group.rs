//! Names the Windows Job Objects that hold what a Terminal or a Bot Worker
//! started, so that the Host can tell whether a process is in one of them,
//! also when another process of Alera owns it.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, OpenJobObjectW,
};
use windows::Win32::System::Threading::GetCurrentProcess;

const JOB_OBJECT_QUERY: u32 = 0x0004;

static CREATED: AtomicU32 = AtomicU32::new(0);

fn name(pid: u32, number: u32) -> HSTRING {
    HSTRING::from(format!("Local\\alera-group-{pid}-{number}"))
}

/// A new Job Object under the next name of this process. Unnamed when somebody
/// else already holds that name, so that no two groups are ever one.
pub(crate) fn create_job() -> windows::core::Result<OwnedHandle> {
    let number = CREATED.fetch_add(1, Ordering::Relaxed);
    let raw = unsafe { CreateJobObjectW(None, &name(std::process::id(), number)) }?;
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    if !taken {
        return Ok(job);
    }
    drop(job);
    let raw = unsafe { CreateJobObjectW(None, PCWSTR::null()) }?;
    Ok(unsafe { OwnedHandle::from_raw_handle(raw.0) })
}

/// Puts this process in a group of its own, which what it starts inherits. It
/// sets no limit, so nothing else changes.
pub(crate) fn join_own() {
    let joined = create_job().and_then(|job| {
        unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), GetCurrentProcess()) }?;
        // The name lasts as long as a handle is open.
        std::mem::forget(job);
        Ok(())
    });
    if let Err(error) = joined {
        tracing::warn!("this process has no group the Host can check: {error}");
    }
}

/// Whether `process` is in a group that the process `pid` made. Any answer
/// that cannot be had is an error, never a no.
pub(crate) fn holds(pid: u32, process: HANDLE) -> windows::core::Result<bool> {
    // Only this process knows how many it made. Another one of Alera makes one.
    let made = match pid == std::process::id() {
        true => CREATED.load(Ordering::Relaxed),
        false => 1,
    };
    for number in 0..made {
        let raw = match unsafe { OpenJobObjectW(JOB_OBJECT_QUERY, false, &name(pid, number)) } {
            Ok(raw) => raw,
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => continue,
            Err(error) => return Err(error),
        };
        let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
        let mut inside = windows::core::BOOL::default();
        unsafe { IsProcessInJob(process, Some(HANDLE(job.as_raw_handle())), &mut inside) }?;
        if inside.as_bool() {
            return Ok(true);
        }
    }
    Ok(false)
}
