//! Whether a file has one name only. A hard link gives a file outside a
//! folder a second name inside it, which no path check can see, so the answer
//! comes from an open handle.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// How many names the open file has.
pub fn open_file_link_count(file: &File) -> io::Result<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Ok(file.metadata()?.nlink())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle as _;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut found = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle stays open for the call, which only fills `found`.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut found) }
            .map_err(io::Error::other)?;
        Ok(u64::from(found.nNumberOfLinks))
    }
}

/// The same for a path, without following a link at its end. It opens for
/// attributes only, so a program that writes the file does not stop it.
pub fn path_link_count(path: &Path) -> io::Result<u64> {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options
            .access_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    open_file_link_count(&options.open(path)?)
}

#[derive(Debug)]
pub enum SingleLinkError {
    /// The file has more than one name.
    Linked,
    /// It could not be opened or counted, which is refused as well.
    Unreadable(io::Error),
}

/// A file with one name, kept open while another reader takes its content by
/// path.
pub struct HeldFile {
    file: same_file::Handle,
}

impl HeldFile {
    /// Windows refuses to rename, delete or write the file while it is held.
    /// Elsewhere [`HeldFile::is_still`] tells afterwards.
    pub fn open(path: &Path) -> Result<Self, SingleLinkError> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            use windows::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            };
            options
                .share_mode(FILE_SHARE_READ.0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
        }
        let file = options.open(path).map_err(SingleLinkError::Unreadable)?;
        let links = open_file_link_count(&file).map_err(SingleLinkError::Unreadable)?;
        if links != 1 {
            return Err(SingleLinkError::Linked);
        }
        let file = same_file::Handle::from_file(file).map_err(SingleLinkError::Unreadable)?;
        Ok(Self { file })
    }

    /// Whether the path still names this file, and it still has one name.
    pub fn is_still(&self, path: &Path) -> bool {
        same_file::Handle::from_path(path).is_ok_and(|now| now == self.file)
            && open_file_link_count(self.file.as_file()).is_ok_and(|links| links == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_name_is_counted_and_refused() {
        let folder = tempfile::tempdir().unwrap();
        let first = folder.path().join("first.txt");
        std::fs::write(&first, "words\n").unwrap();
        assert_eq!(path_link_count(&first).unwrap(), 1);
        let held = HeldFile::open(&first).unwrap();
        assert!(held.is_still(&first));
        drop(held);

        let second = folder.path().join("second.txt");
        std::fs::hard_link(&first, &second).unwrap();
        assert_eq!(path_link_count(&second).unwrap(), 2);
        assert!(matches!(
            HeldFile::open(&second),
            Err(SingleLinkError::Linked)
        ));
    }

    #[test]
    fn a_missing_file_is_not_counted_as_single() {
        let folder = tempfile::tempdir().unwrap();
        assert!(path_link_count(&folder.path().join("none")).is_err());
        assert!(matches!(
            HeldFile::open(&folder.path().join("none")),
            Err(SingleLinkError::Unreadable(_))
        ));
    }
}
