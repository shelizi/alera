//! The secrets of connectors. They are written and used, never read back to
//! anyone.

use std::path::{Path, PathBuf};

use alera_core::runtime::{
    create_private_runtime_file, prepare_private_runtime_directory, set_private_file_permissions,
};

use crate::native_credential_entry::{self as keyring, native_credential_entry};
use crate::terminal_host::diagnostics::redaction::register_secret;

const KEYRING_SERVICE: &str = "dev.leynier.alera.connectors";
const FALLBACK_DIRECTORY: &str = "connector-credentials";

/// Blocking, so callers go through `spawn_blocking`.
pub(crate) trait SecretStore: Send + Sync {
    fn load(&self, name: &str) -> Result<Option<String>, ()>;
    fn save(&self, name: &str, value: &str) -> Result<(), ()>;
    fn delete(&self, name: &str) -> Result<(), ()>;
}

/// The keyring of the system, with a private file where Linux has none. Errors
/// carry nothing, so that no value ends in a log.
pub(crate) struct SystemSecrets {
    runtime_dir: PathBuf,
    runtime_id: String,
}

impl SystemSecrets {
    pub(crate) fn new(runtime_dir: &Path, runtime_id: &str) -> Self {
        Self {
            runtime_dir: runtime_dir.to_path_buf(),
            runtime_id: runtime_id.to_owned(),
        }
    }

    fn account(&self, name: &str) -> String {
        format!("{}:{name}", self.runtime_id)
    }

    fn fallback(&self, name: &str) -> PathBuf {
        let file: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        self.runtime_dir.join(FALLBACK_DIRECTORY).join(file)
    }
}

impl SecretStore for SystemSecrets {
    fn load(&self, name: &str) -> Result<Option<String>, ()> {
        let stored = native_credential_entry(KEYRING_SERVICE, &self.account(name))
            .and_then(|entry| entry.get_password());
        let value = match stored {
            Ok(value) => Some(value),
            Err(error) => {
                if !matches!(error, keyring::Error::NoEntry) && !cfg!(target_os = "linux") {
                    return Err(());
                }
                match std::fs::read_to_string(self.fallback(name)) {
                    Ok(value) => Some(value),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(_) => return Err(()),
                }
            }
        };
        if let Some(value) = &value {
            register_secret(value);
        }
        Ok(value)
    }

    fn save(&self, name: &str, value: &str) -> Result<(), ()> {
        register_secret(value);
        let saved = native_credential_entry(KEYRING_SERVICE, &self.account(name))
            .and_then(|entry| entry.set_password(value));
        let path = self.fallback(name);
        match saved {
            Ok(()) => {
                let _ = std::fs::remove_file(path);
                Ok(())
            }
            Err(_) if cfg!(target_os = "linux") => write_private(&path, value).ok_or(()),
            Err(_) => Err(()),
        }
    }

    fn delete(&self, name: &str) -> Result<(), ()> {
        let deleted = native_credential_entry(KEYRING_SERVICE, &self.account(name))
            .and_then(|entry| entry.delete_credential());
        if let Err(error) = deleted {
            if !matches!(error, keyring::Error::NoEntry) && !cfg!(target_os = "linux") {
                return Err(());
            }
        }
        match std::fs::remove_file(self.fallback(name)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(()),
            _ => Ok(()),
        }
    }
}

fn write_private(path: &Path, value: &str) -> Option<()> {
    use std::io::Write as _;
    prepare_private_runtime_directory(path.parent()?).ok()?;
    let temporary = path.with_extension("tmp");
    let mut file = create_private_runtime_file(&temporary).ok()?;
    file.write_all(value.as_bytes()).ok()?;
    file.sync_all().ok()?;
    std::fs::rename(&temporary, path).ok()?;
    set_private_file_permissions(path).ok()
}
