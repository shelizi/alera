use std::fs;
use std::io;
use std::path::Path;

#[cfg(windows)]
use std::path::Component;

use git2::{Repository, Status, StatusEntry};

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

#[cfg(windows)]
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Remove links inside a worktree before Git recursively removes its folder.
/// Every entry is inspected without following it before a directory is visited.
pub fn detach_worktree_directory_links(root: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(at_path(root, error)),
    };
    if is_link(&metadata) {
        return Err(at_path(
            root,
            io::Error::new(io::ErrorKind::InvalidInput, "worktree root is a link"),
        ));
    }
    if !metadata.is_dir() {
        return Err(at_path(
            root,
            io::Error::new(io::ErrorKind::NotADirectory, "worktree root is not a directory"),
        ));
    }
    visit_directory(root)
}

fn visit_directory(directory: &Path) -> io::Result<()> {
    let entries = fs::read_dir(directory).map_err(|error| at_path(directory, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| at_path(directory, error))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| at_path(&path, error))?;
        if is_link(&metadata) {
            remove_link(&path, &metadata).map_err(|error| at_path(&path, error))?;
        } else if metadata.is_dir() {
            visit_directory(&path)?;
        }
    }
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        return metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    }
    #[cfg(not(windows))]
    false
}

fn remove_link(path: &Path, metadata: &fs::Metadata) -> io::Result<()> {
    #[cfg(windows)]
    if metadata.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return fs::remove_dir(path);
    }
    let _ = metadata;
    fs::remove_file(path)
}

fn at_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

/// True only for a new, ignored Windows junction status entry.
pub fn is_ignored_junction(repo: &Repository, relative_path: &str, status: Status) -> bool {
    if status != Status::WT_NEW {
        return false;
    }
    #[cfg(windows)]
    {
        return ignored_junction(repo, relative_path);
    }
    #[cfg(not(windows))]
    {
        let _ = (repo, relative_path);
        false
    }
}

pub fn status_entry_is_ignored_junction(repo: &Repository, entry: &StatusEntry<'_>) -> bool {
    entry
        .path()
        .is_ok_and(|path| is_ignored_junction(repo, path, entry.status()))
}

#[cfg(windows)]
fn ignored_junction(repo: &Repository, relative_path: &str) -> bool {
    let relative = Path::new(relative_path);
    if relative_path.is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return false;
    }
    let Some(workdir) = repo.workdir() else {
        return false;
    };
    let path = workdir.join(relative);
    if !is_junction(&path) {
        return false;
    }
    let directory_path = format!("{}/", relative_path.replace('\\', "/").trim_end_matches('/'));
    repo.status_should_ignore(&directory_path).unwrap_or(false)
}

#[cfg(windows)]
fn is_junction(path: &Path) -> bool {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FileAttributeTagInfo, GetFileInformationByHandleEx, OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    const FILE_READ_ATTRIBUTES: u32 = 0x0080;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

    let wide = path.as_os_str().encode_wide().chain(once(0)).collect::<Vec<_>>();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    };
    let Ok(handle) = handle else {
        return false;
    };
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    let result = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileAttributeTagInfo,
            (&mut info as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    result.is_ok()
        && info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0
        && info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        && info.ReparseTag == 0xA000_0003
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    struct DirectoryLinkGuard(std::path::PathBuf);

    impl Drop for DirectoryLinkGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    fn create_junction(link: &Path, target: &Path) -> DirectoryLinkGuard {
        let output = crate::child_process::windowless_command("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("create junction");
        assert!(
            output.status.success(),
            "junction setup failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        DirectoryLinkGuard(link.to_path_buf())
    }

    #[test]
    fn only_ignored_new_junction_statuses_are_filtered() {
        let directory = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let repo = Repository::init(directory.path()).unwrap();
        let root = repo.workdir().unwrap();
        std::fs::write(root.join(".gitignore"), "ignored-link/\nignored-symlink/\n").unwrap();
        let _ignored_junction = create_junction(&root.join("ignored-link"), target.path());
        let _visible_junction = create_junction(&root.join("visible-link"), target.path());

        assert!(is_ignored_junction(&repo, "ignored-link", Status::WT_NEW));
        assert!(!is_ignored_junction(&repo, "visible-link", Status::WT_NEW));
        assert!(!is_ignored_junction(&repo, "ignored-link", Status::WT_MODIFIED));
        assert!(!is_ignored_junction(
            &repo,
            "ignored-link",
            Status::WT_NEW | Status::INDEX_NEW
        ));

        let mut options = git2::StatusOptions::new();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .include_ignored(false);
        let statuses = repo.statuses(Some(&mut options)).unwrap();
        let remaining = statuses
            .iter()
            .filter(|entry| !status_entry_is_ignored_junction(&repo, entry))
            .filter_map(|entry| entry.path().ok())
            .collect::<Vec<_>>();
        assert!(!remaining.contains(&"ignored-link"));
        assert!(remaining.contains(&"visible-link"));

        let symlink = root.join("ignored-symlink");
        let linked = std::os::windows::fs::symlink_dir(target.path(), &symlink);
        if linked.is_ok() {
            let _symlink = DirectoryLinkGuard(symlink);
            assert!(!is_ignored_junction(&repo, "ignored-symlink", Status::WT_NEW));
        }
    }
}
