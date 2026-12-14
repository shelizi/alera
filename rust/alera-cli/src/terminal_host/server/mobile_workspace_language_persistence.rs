//! Local OS credential storage is the trust anchor. A writable policy file
//! is never an authorization by itself. Two fixed slots permit atomic
//! replacement without destroying the previously anchored policy.
use super::{invalid_policy, Policy, MAX_POLICY_BYTES};
use crate::native_credential_entry as keyring;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::workspace_files::{
    open_workspace_file_root, read_workspace_text_snapshot_from_root,
};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

const SERVICE: &str = "dev.leynier.alera.mobile-language-navigation.v1";

fn unavailable() -> HostError {
    HostError::state(
        "Local language approval credential storage is unavailable; navigation is disabled",
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seal {
    slot: u8,
    digest: String,
}

impl Seal {
    fn parse(value: &str) -> HostResult<Self> {
        let mut fields = value.split(':');
        if fields.next() != Some("v1") {
            return Err(invalid_policy());
        }
        let slot = match fields.next() {
            Some("a") => 0,
            Some("b") => 1,
            _ => return Err(invalid_policy()),
        };
        let digest = fields.next().ok_or_else(invalid_policy)?;
        if fields.next().is_some()
            || digest.len() != 64
            || !digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid_policy());
        }
        Ok(Self {
            slot,
            digest: digest.into(),
        })
    }

    fn encode(&self) -> String {
        format!(
            "v1:{}:{}",
            if self.slot == 0 { "a" } else { "b" },
            self.digest
        )
    }

    fn filename(&self) -> &'static str {
        if self.slot == 0 {
            "mobile-language-navigation.local-a.json"
        } else {
            "mobile-language-navigation.local-b.json"
        }
    }
}

trait SealBackend: Send + Sync {
    fn read(&self) -> HostResult<Option<String>>;
    fn write(&self, value: &str) -> HostResult<()>;
}

struct NativeSeal {
    user: String,
}

fn credential_user(root: &Path) -> HostResult<String> {
    let identity = root.to_str().ok_or_else(unavailable)?;
    #[cfg(windows)]
    let identity = identity.replace('\\', "/").to_lowercase();
    Ok(hex::encode(Sha256::digest(identity.as_bytes())))
}

impl SealBackend for NativeSeal {
    fn read(&self) -> HostResult<Option<String>> {
        match keyring::native_credential_entry(SERVICE, &self.user)
            .and_then(|entry| entry.get_password())
        {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(unavailable()),
        }
    }

    fn write(&self, value: &str) -> HostResult<()> {
        keyring::native_credential_entry(SERVICE, &self.user)
            .and_then(|entry| entry.set_password(value))
            .map_err(|_| unavailable())
    }
}

#[derive(Clone)]
pub(super) struct ApprovalStorage {
    root: PathBuf,
    backend: Arc<dyn SealBackend>,
}

impl ApprovalStorage {
    pub(super) fn native(runtime_dir: &Path) -> HostResult<Self> {
        let root = dunce::canonicalize(runtime_dir).map_err(|_| unavailable())?;
        if !root.is_dir() || !alera_core::language_navigation::npm::local_absolute(&root) {
            return Err(unavailable());
        }
        // The canonical runtime location is independent of mutable database
        // profile identifiers and separates distinct local Host profiles.
        let user = credential_user(&root)?;
        Ok(Self {
            root,
            backend: Arc::new(NativeSeal { user }),
        })
    }

    pub(super) fn anchor(&self) -> HostResult<Option<Seal>> {
        self.backend.read()?.as_deref().map(Seal::parse).transpose()
    }

    pub(super) fn has_policy_files(&self) -> HostResult<bool> {
        self.ensure_root()?;
        for name in [
            "mobile-language-navigation.local-a.json",
            "mobile-language-navigation.local-b.json",
        ] {
            match std::fs::symlink_metadata(self.root.join(name)) {
                Ok(_) => return Ok(true),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(unavailable()),
            }
        }
        Ok(false)
    }

    fn ensure_root(&self) -> HostResult<()> {
        if dunce::canonicalize(&self.root).ok().as_ref() != Some(&self.root) {
            return Err(unavailable());
        }
        Ok(())
    }

    pub(super) fn read_policy(&self, seal: &Seal) -> HostResult<Policy> {
        self.ensure_root()?;
        let root = open_workspace_file_root(self.root.to_str().ok_or_else(unavailable)?)
            .map_err(|_| invalid_policy())?;
        let text = read_workspace_text_snapshot_from_root(&root, seal.filename(), MAX_POLICY_BYTES)
            .map_err(|_| invalid_policy())?
            .ok_or_else(invalid_policy)?;
        if hex::encode(Sha256::digest(text.as_bytes())) != seal.digest {
            return Err(invalid_policy());
        }
        Policy::parse(&text)
    }

    /// Must run under the existing exclusive Runtime Host owner and actor.
    /// On any error the caller invalidates live authority, since an OS
    /// credential write may have committed despite a lost acknowledgement.
    pub(super) fn commit(&self, expected: Option<&Seal>, policy: &Policy) -> HostResult<Seal> {
        self.ensure_root()?;
        if self.anchor()?.as_ref() != expected {
            return Err(unavailable());
        }
        let bytes = serde_json::to_vec(policy).map_err(|_| invalid_policy())?;
        if bytes.len() > MAX_POLICY_BYTES as usize {
            return Err(invalid_policy());
        }
        if Policy::parse(std::str::from_utf8(&bytes).map_err(|_| invalid_policy())?)? != *policy {
            return Err(invalid_policy());
        }
        let next = Seal {
            slot: expected.map_or(0, |seal| 1 - seal.slot),
            digest: hex::encode(Sha256::digest(&bytes)),
        };
        // Never open an existing, potentially substituted file for writing.
        let mut temp = tempfile::NamedTempFile::new_in(&self.root).map_err(|_| unavailable())?;
        temp.write_all(&bytes).map_err(|_| unavailable())?;
        temp.as_file().sync_all().map_err(|_| unavailable())?;
        temp.persist(self.root.join(next.filename()))
            .map_err(|_| unavailable())?;
        #[cfg(unix)]
        std::fs::File::open(&self.root)
            .and_then(|dir| dir.sync_all())
            .map_err(|_| unavailable())?;
        // Read through the same bounded no-symlink reader used at startup.
        if self.read_policy(&next)? != *policy || self.anchor()?.as_ref() != expected {
            return Err(unavailable());
        }
        // An empty policy is still anchored; deleting a credential here
        // would accidentally restore the older operator startup seal.
        self.backend.write(&next.encode())?;
        if self.anchor()?.as_ref() != Some(&next) || self.read_policy(&next)? != *policy {
            return Err(unavailable());
        }
        Ok(next)
    }
}

#[cfg(test)]
pub(super) mod testing {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    pub(in super::super) struct MemorySeal {
        value: Mutex<Option<String>>,
        fail: Mutex<bool>,
    }

    impl MemorySeal {
        pub(in super::super) fn fail(&self, value: bool) {
            *self.fail.lock().unwrap() = value;
        }
    }

    impl SealBackend for MemorySeal {
        fn read(&self) -> HostResult<Option<String>> {
            if *self.fail.lock().unwrap() {
                return Err(unavailable());
            }
            Ok(self.value.lock().unwrap().clone())
        }

        fn write(&self, value: &str) -> HostResult<()> {
            if *self.fail.lock().unwrap() {
                return Err(unavailable());
            }
            *self.value.lock().unwrap() = Some(value.into());
            Ok(())
        }
    }

    pub(in super::super) fn storage(root: &Path) -> (ApprovalStorage, Arc<MemorySeal>) {
        let backend = Arc::new(MemorySeal::default());
        (
            ApprovalStorage {
                root: dunce::canonicalize(root).unwrap(),
                backend: backend.clone(),
            },
            backend,
        )
    }

    /// Use a randomly named disposable profile and only its own credential.
    #[test]
    #[ignore = "requires disposable native OS credential storage"]
    fn host_language_navigation_native_keyring_disposable_restart_revoke() {
        use super::super::{Approval, LocalLanguageApprovals};
        use alera_core::language_navigation::providers::LocalLanguageServer;
        use std::collections::BTreeMap;
        assert_eq!(
            std::env::var("ALERA_LSP_KEYRING_TEST_DISPOSABLE").as_deref(),
            Ok("1")
        );
        let directory = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(directory.path()).unwrap();
        let runtime = root.join("runtime");
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&runtime).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let tool = root.join(if cfg!(windows) {
            "fixture.exe"
        } else {
            "fixture"
        });
        std::fs::write(&tool, b"synthetic, never launched").unwrap();
        let store = ApprovalStorage::native(&runtime).unwrap();
        let user = credential_user(&dunce::canonicalize(&runtime).unwrap()).unwrap();
        // Refuse to touch any occupied slot.
        assert_eq!(store.anchor().unwrap(), None);
        struct Cleanup(String);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = keyring::native_credential_entry(SERVICE, &self.0)
                    .and_then(|entry| entry.delete_credential());
            }
        }
        let cleanup = Cleanup(user.clone());
        let policy = Policy {
            version: 1,
            workspaces: vec![Approval {
                workspace_id: "synthetic-workspace".into(),
                instance_id: "synthetic-instance".into(),
                root: workspace.to_str().unwrap().into(),
                servers: BTreeMap::from([(
                    "rust".into(),
                    LocalLanguageServer {
                        provider_id: "rust.rust-analyzer".into(),
                        executable: tool.to_str().unwrap().into(),
                        node_entrypoint: None,
                    },
                )]),
            }],
        };
        let approved = store.commit(None, &policy).unwrap();
        let restarted = ApprovalStorage::native(&runtime).unwrap();
        assert_eq!(restarted.anchor().unwrap(), Some(approved.clone()));
        assert_eq!(restarted.read_policy(&approved).unwrap(), policy);
        let restored = LocalLanguageApprovals::restore(restarted.clone(), None).unwrap();
        assert!(restored.current.has_authority());
        drop(restored);
        let revoked = restarted.commit(Some(&approved), &Policy::empty()).unwrap();
        let reopened = ApprovalStorage::native(&runtime).unwrap();
        assert_eq!(reopened.anchor().unwrap(), Some(revoked.clone()));
        assert_eq!(reopened.read_policy(&revoked).unwrap(), Policy::empty());
        assert!(!LocalLanguageApprovals::restore(reopened.clone(), None)
            .unwrap()
            .current
            .has_authority());
        keyring::native_credential_entry(SERVICE, &user)
            .unwrap()
            .delete_credential()
            .unwrap();
        assert_eq!(reopened.anchor().unwrap(), None);
        drop(cleanup);
    }
}
