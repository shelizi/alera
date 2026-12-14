//! Local process and filesystem observations. No subprocesses or remote probes.
use std::path::Path;

#[cfg(unix)]
pub(super) fn cpu_nanos() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the supplied output on success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) } != 0 {
        return None;
    }
    let usage = unsafe { usage.assume_init() };
    let nanos = |value: libc::timeval| {
        u64::try_from(value.tv_sec)
            .ok()?
            .checked_mul(1_000_000_000)?
            .checked_add(u64::try_from(value.tv_usec).ok()?.checked_mul(1000)?)
    };
    nanos(usage.ru_utime)?.checked_add(nanos(usage.ru_stime)?)
}

#[cfg(target_os = "linux")]
pub(super) fn resident_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    parse_linux_rss(&status)
}

#[cfg(any(target_os = "linux", test))]
fn parse_linux_rss(status: &str) -> Option<u64> {
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let mut fields = line.split_ascii_whitespace();
    let kib = fields.next()?.parse::<u64>().ok()?;
    if fields.next()? != "kB" || fields.next().is_some() {
        return None;
    }
    kib.checked_mul(1024)
}

#[cfg(all(unix, not(target_os = "linux")))]
pub(super) fn resident_bytes() -> Option<u64> {
    // ru_maxrss is a peak, not the current resident size.
    None
}

#[cfg(unix)]
pub(super) fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path is NUL terminated and the output is initialized on success.
    if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let bytes = u128::from(info.f_bavail) * u128::from(info.f_frsize);
    u64::try_from(bytes).ok()
}

#[cfg(windows)]
pub(super) fn cpu_nanos() -> Option<u64> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::Threading::{GetCurrentProcess, GetProcessTimes},
    };
    let mut created: FILETIME = unsafe { std::mem::zeroed() };
    let mut exited = created;
    let mut kernel = created;
    let mut user = created;
    // SAFETY: the pseudo-handle is valid and all four output structs are writable.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    let ticks =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    ticks(kernel).checked_add(ticks(user))?.checked_mul(100)
}

#[cfg(windows)]
pub(super) fn resident_bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    counters.cb = size;
    // SAFETY: the buffer is correctly sized for the current process.
    if unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } == 0 {
        return None;
    }
    Some(counters.WorkingSetSize as u64)
}

#[cfg(windows)]
pub(super) fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    if !path.is_dir() {
        return None;
    }
    let mut path: Vec<u16> = path.as_os_str().encode_wide().collect();
    if path.is_empty() || path.contains(&0) {
        return None;
    }
    if path.last() != Some(&(b'\\' as u16)) {
        path.push(b'\\' as u16);
    }
    path.push(0);
    let mut available = 0u64;
    // SAFETY: the path is NUL terminated, and optional unused outputs may be null.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return None;
    }
    Some(available)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn cpu_nanos() -> Option<u64> {
    None
}
#[cfg(not(any(unix, windows)))]
pub(super) fn resident_bytes() -> Option<u64> {
    None
}
#[cfg(not(any(unix, windows)))]
pub(super) fn free_bytes(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_rss_parser_does_not_confuse_peak_or_invalid_units() {
        assert_eq!(
            parse_linux_rss("VmHWM: 900 kB\nVmRSS: 123 kB\n"),
            Some(125952)
        );
        for value in [
            "VmHWM: 900 kB",
            "VmRSS: 4 MB",
            "VmRSS: 18446744073709551615 kB",
            "VmRSS: 4 kB extra",
        ] {
            assert_eq!(parse_linux_rss(value), None);
        }
    }
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn actual_process_and_local_volume_observations_are_available() {
        let dir = tempfile::tempdir().unwrap();
        let first = cpu_nanos().unwrap();
        assert!(cpu_nanos().unwrap() >= first);
        assert!(resident_bytes().unwrap() > 0);
        assert!(free_bytes(dir.path()).is_some());
        assert!(free_bytes(&dir.path().join("nonexistent")).is_none());
    }
}
