use std::fs;
use std::io;
use std::path::Path;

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
