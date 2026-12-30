use crate::native_credential_entry as keyring;
use std::path::{Path, PathBuf};

use alera_core::runtime::{
    create_private_runtime_file, prepare_private_runtime_directory, set_private_file_permissions,
};
use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const KEYRING_SERVICE: &str = "dev.leynier.alera.account";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredAccountCredential {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) account_id: Option<String>,
    pub(crate) refresh_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) relay_private_key_b64: Option<String>,
    #[serde(default = "default_relay_key_version")]
    pub(crate) relay_key_version: i32,
}

fn default_relay_key_version() -> i32 {
    1
}

#[derive(Clone)]
pub(crate) struct AccountCredentialStore {
    runtime_dir: PathBuf,
    runtime_id: String,
    origin_digest: String,
    #[cfg(any(test, all(debug_assertions, feature = "isolated-host-conformance")))]
    isolated_test_file: bool,
}

impl AccountCredentialStore {
    pub(crate) fn new(runtime_dir: PathBuf, runtime_id: String, canonical_origin: &str) -> Self {
        Self {
            runtime_dir,
            runtime_id,
            origin_digest: hex::encode(Sha256::digest(canonical_origin.as_bytes())),
            // A test Host leaves nothing in the credential store of the user.
            #[cfg(any(test, all(debug_assertions, feature = "isolated-host-conformance")))]
            isolated_test_file: cfg!(feature = "isolated-host-conformance")
                && std::env::var_os("ALERA_TEST_ISOLATED_HOST").is_some_and(|value| value == "1"),
        }
    }

    #[cfg(test)]
    pub(crate) fn isolate_test_credentials(&mut self) {
        self.isolated_test_file = true;
    }

    #[cfg(test)]
    pub(crate) fn is_isolated_test_file(&self) -> bool {
        self.isolated_test_file
    }

    pub(crate) async fn load(&self) -> Result<Option<StoredAccountCredential>> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.load_blocking())
            .await
            .context("credential read task failed")?
    }

    pub(crate) async fn save(&self, credential: &StoredAccountCredential) -> Result<()> {
        let this = self.clone();
        let credential = credential.clone();
        tokio::task::spawn_blocking(move || this.save_blocking(&credential))
            .await
            .context("credential write task failed")?
    }

    pub(crate) async fn delete(&self) -> Result<()> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.delete_blocking())
            .await
            .context("credential delete task failed")?
    }

    fn load_blocking(&self) -> Result<Option<StoredAccountCredential>> {
        #[cfg(any(test, all(debug_assertions, feature = "isolated-host-conformance")))]
        if self.isolated_test_file {
            return self.load_fallback();
        }
        match self.keyring_entry().and_then(|entry| entry.get_password()) {
            Ok(value) => Ok(Some(serde_json::from_str(&value)?)),
            Err(keyring::Error::NoEntry) => self.load_fallback(),
            Err(error) if cfg!(target_os = "linux") => {
                eprintln!("alera keyring unavailable, using private file fallback: {error}");
                self.load_fallback()
            }
            Err(error) => Err(error.into()),
        }
    }

    fn save_blocking(&self, credential: &StoredAccountCredential) -> Result<()> {
        let value = serde_json::to_string(credential)?;
        #[cfg(any(test, all(debug_assertions, feature = "isolated-host-conformance")))]
        if self.isolated_test_file {
            return write_fallback(&self.fallback_path(), value.as_bytes());
        }
        match self
            .keyring_entry()
            .and_then(|entry| entry.set_password(&value))
        {
            Ok(()) => {
                remove_fallback(&self.fallback_path())?;
                Ok(())
            }
            Err(error) if cfg!(target_os = "linux") => {
                eprintln!("alera keyring unavailable, using private file fallback: {error}");
                write_fallback(&self.fallback_path(), value.as_bytes())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn delete_blocking(&self) -> Result<()> {
        #[cfg(any(test, all(debug_assertions, feature = "isolated-host-conformance")))]
        if self.isolated_test_file {
            return remove_fallback(&self.fallback_path());
        }
        let keyring_result = self
            .keyring_entry()
            .and_then(|entry| entry.delete_credential());
        if let Err(error) = keyring_result {
            if !matches!(error, keyring::Error::NoEntry) && !cfg!(target_os = "linux") {
                return Err(error.into());
            }
        }
        remove_fallback(&self.fallback_path())
    }

    fn load_fallback(&self) -> Result<Option<StoredAccountCredential>> {
        let path = self.fallback_path();
        if !path.exists() {
            return Ok(None);
        }
        let value = std::fs::read_to_string(&path)?;
        Ok(Some(serde_json::from_str(&value)?))
    }

    fn keyring_entry(&self) -> keyring::Result<keyring::Entry> {
        crate::native_credential_entry::native_credential_entry(
            KEYRING_SERVICE,
            &self.credential_user(),
        )
    }

    fn fallback_path(&self) -> PathBuf {
        self.runtime_dir.join(format!(
            "alera-account.{}.credentials.json",
            self.origin_digest
        ))
    }

    fn credential_user(&self) -> String {
        format!("{}:cloud-v1:{}", self.runtime_id, self.origin_digest)
    }
}

#[cfg(test)]
#[test]
fn cloud_credential_slots_are_origin_isolated() {
    let dir = PathBuf::from("fixture");
    let a = AccountCredentialStore::new(dir.clone(), "runtime".into(), "https://a.test");
    let b = AccountCredentialStore::new(dir.clone(), "runtime".into(), "https://b.test");
    assert_ne!(a.credential_user(), b.credential_user());
    assert_ne!(a.fallback_path(), b.fallback_path());
    assert_ne!(
        a.fallback_path(),
        dir.join("alera-account.credentials.json")
    );
}

fn write_fallback(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        prepare_private_runtime_directory(parent)?;
    }
    let temp = path.with_extension("json.tmp");
    let mut file = create_private_runtime_file(&temp)?;
    use std::io::Write as _;
    file.write_all(contents)?;
    file.sync_all()?;
    std::fs::rename(&temp, path)?;
    set_private_file_permissions(path)?;
    Ok(())
}

fn remove_fallback(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{write_fallback, StoredAccountCredential};

    #[cfg(unix)]
    #[test]
    fn fallback_file_is_private() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runtime").join("credentials.json");
        let value = serde_json::to_vec(&StoredAccountCredential {
            account_id: Some("fixture".into()),
            refresh_token: "secret".to_string(),
            relay_private_key_b64: None,
            relay_key_version: 1,
        })
        .unwrap();
        write_fallback(&path, &value).unwrap();

        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
