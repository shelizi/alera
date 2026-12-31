//! Where an opened file truly lies, and which file it is. What was checked by
//! its path may be another file by the time it is opened, when a folder above
//! it became a link meanwhile. The handle cannot be swapped.
use std::fs::File;
use std::path::{Path, PathBuf};

pub(super) type FileId = (u64, u64);

/// Both spellings Windows uses for one place.
fn spelled(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

/// Whether the opened file is the one at `expected`, a path without links.
pub(super) fn lies_at(file: &File, expected: &Path) -> bool {
    // These file systems mostly ignore case, and resolving a path there can keep
    // the case it was asked in.
    let same = |one: String, other: String| match cfg!(any(windows, target_os = "macos")) {
        true => one.eq_ignore_ascii_case(&other),
        false => one == other,
    };
    final_path(file).is_some_and(|found| same(spelled(&found), spelled(expected)))
}

#[cfg(windows)]
pub(super) fn final_path(file: &File) -> Option<PathBuf> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{GetFinalPathNameByHandleW, VOLUME_NAME_DOS};

    let handle = HANDLE(file.as_raw_handle());
    let mut buffer = vec![0u16; 32_768];
    // VOLUME_NAME_DOS also selects the normalized name.
    let length = unsafe { GetFinalPathNameByHandleW(handle, &mut buffer, VOLUME_NAME_DOS) };
    let length = length as usize;
    (length > 0 && length < buffer.len())
        .then(|| std::ffi::OsString::from_wide(&buffer[..length]).into())
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn final_path(file: &File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
}

#[cfg(target_os = "macos")]
pub(super) fn final_path(file: &File) -> Option<PathBuf> {
    use std::os::{fd::AsRawFd, unix::ffi::OsStringExt};
    let mut buffer = vec![0u8; libc::PATH_MAX as usize];
    // F_GETPATH writes at most PATH_MAX bytes, ending with a zero.
    let done = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) };
    if done == -1 {
        return None;
    }
    let end = buffer.iter().position(|byte| *byte == 0)?;
    buffer.truncate(end);
    Some(std::ffi::OsString::from_vec(buffer).into())
}

#[cfg(windows)]
pub(super) fn identity(file: &File) -> Option<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The handle is open and the structure is the one the call fills.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.ok()?;
    let index = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    Some((u64::from(info.dwVolumeSerialNumber), index))
}

/// Of the entry itself, so of a link and not of what it points to.
#[cfg(windows)]
pub(super) fn identity_at(path: &Path) -> Option<FileId> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    identity(&file)
}

#[cfg(unix)]
pub(super) fn identity(file: &File) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    file.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

#[cfg(unix)]
pub(super) fn identity_at(path: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path).ok()?;
    Some((meta.dev(), meta.ino()))
}

#[cfg(test)]
#[path = "file_handle_place_tests.rs"]
mod tests;
