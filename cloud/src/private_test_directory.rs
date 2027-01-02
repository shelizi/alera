//! A temporary folder as private as the ones an operator provisions.
//! `tempfile` follows the umask, which lets others read it on Unix.

pub(crate) fn private_tempdir() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let private = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(directory.path(), private).unwrap();
    }
    directory
}
