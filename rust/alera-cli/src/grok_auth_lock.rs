use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct GrokAuthFileLock {
    _file: File,
}

impl GrokAuthFileLock {
    pub(crate) fn acquire(auth_path: &Path) -> io::Result<Self> {
        let lock_path = auth_lock_path(auth_path);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(lock_path)?;
        file.try_lock()?;
        Ok(Self { _file: file })
    }
}

fn auth_lock_path(auth_path: &Path) -> PathBuf {
    let mut path = auth_path.as_os_str().to_os_string();
    path.push(".lock");
    PathBuf::from(path)
}

#[cfg(test)]
#[path = "grok_auth_lock_tests.rs"]
mod tests;
