//! Optional cooperative offline fence shared by Relay, Web Admin and the
//! private CLI. It is not a replacement for stopping external DB writers.
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions},
    io::ErrorKind,
    path::Path,
};

const LOCK: &str = "maintenance.lock";
const ENABLED: &str = "ALERA_PRIVATE_MAINTENANCE_FENCE";

pub(super) fn enabled() -> anyhow::Result<bool> {
    match super::optional_value(ENABLED)?.as_deref() {
        None | Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => anyhow::bail!("{ENABLED} must be 0 or 1"),
    }
}
fn root() -> anyhow::Result<std::path::PathBuf> {
    super::settings::root()?.context("maintenance fencing requires ALERA_WEB_ADMIN_STATE_DIR")
}
// Never replace an existing lock inode. All participating processes must
// mount the exact same protected local directory, with normal OS file locks.
fn initialize_at(dir: &Path) -> anyhow::Result<()> {
    super::live_diagnostics::private_directory(dir)?;
    let path = dir.join(LOCK);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path) {
        Ok(file) => {
            file.sync_all()?;
            #[cfg(unix)]
            File::open(dir)?.sync_all()?;
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            super::live_diagnostics::regular_file(&path)?;
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}
fn open_at(dir: &Path, exclusive: bool) -> anyhow::Result<File> {
    super::live_diagnostics::private_directory(dir)?;
    let path = dir.join(LOCK);
    super::live_diagnostics::regular_file(&path)
        .context("maintenance lock missing or invalid; run private maintenance-init offline")?;
    let mut options = OpenOptions::new();
    options.read(true).write(exclusive);
    let file = options.open(path)?;
    ensure!(file.metadata()?.is_file(), "invalid maintenance lock");
    Ok(file)
}
fn acquire_at(dir: &Path, exclusive: bool) -> anyhow::Result<File> {
    let file = open_at(dir, exclusive)?;
    if exclusive {
        file.try_lock().map_err(|_|anyhow::anyhow!("offline maintenance blocked: stop Relay, Web Admin and other private CLI operations"))?;
    } else {
        file.try_lock_shared().map_err(|_| {
            anyhow::anyhow!("private database unavailable: exclusive offline maintenance is active")
        })?;
    }
    Ok(file)
}
pub(super) fn initialize() -> anyhow::Result<Value> {
    ensure!(enabled()?, "enable ALERA_PRIVATE_MAINTENANCE_FENCE=1 first");
    initialize_at(&root()?)?;
    Ok(json!({"enabled":true,"initialized":true,"cooperativeOnly":true}))
}
pub(super) fn status() -> anyhow::Result<Value> {
    if !enabled()? {
        return Ok(json!({"enabled":false,"offlineAvailable":null,"cooperativeOnly":true}));
    }
    let root = root()?;
    let file = open_at(&root, true)?;
    let available = file.try_lock().is_ok();
    // The probe's lock is released before returning; offline commands
    // must acquire their own exclusive lock.
    drop(file);
    Ok(json!({"enabled":true,"offlineAvailable":available,"cooperativeOnly":true}))
}
pub(super) fn acquire(exclusive: bool) -> anyhow::Result<Option<File>> {
    if !enabled()? {
        return Ok(None);
    }
    Ok(Some(acquire_at(&root()?, exclusive)?))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn shared_writers_fence_exclusive_maintenance_until_all_close() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert!(acquire_at(dir.path(), false).is_err());
        initialize_at(dir.path()).unwrap();
        let relay = acquire_at(dir.path(), false).unwrap();
        initialize_at(dir.path()).unwrap();
        let admin = acquire_at(dir.path(), false).unwrap();
        assert!(acquire_at(dir.path(), true).is_err());
        drop(relay);
        assert!(acquire_at(dir.path(), true).is_err());
        drop(admin);
        let migration = acquire_at(dir.path(), true).unwrap();
        assert!(acquire_at(dir.path(), false).is_err());
        assert!(acquire_at(dir.path(), true).is_err());
        drop(migration);
        assert!(acquire_at(dir.path(), false).is_ok());
    }
    #[test]
    fn refuses_directory_as_lock_file() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::create_dir(dir.path().join(LOCK)).unwrap();
        assert!(initialize_at(dir.path()).is_err());
        assert!(acquire_at(dir.path(), true).is_err());
    }
}
