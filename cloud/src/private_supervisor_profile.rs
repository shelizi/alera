//! Durable active native-supervisor deployment. Only a database locator and
//! private directory identity are persisted; never a PostgreSQL URL or password.
use super::{live_diagnostics, migration, optional_value, settings};
use crate::{database::DatabaseDriver, private_postgres_store::PrivatePostgresStore};
use anyhow::{ensure, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

const ACTIVE: &str = "supervisor-active.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "driver", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Locator {
    Sqlite {
        path: PathBuf,
    },
    Postgres {
        #[serde(rename = "urlFile")]
        url_file: PathBuf,
        identity: String,
    },
}
impl Locator {
    pub(super) fn sqlite(path: PathBuf) -> Self {
        Self::Sqlite { path }
    }
    pub(super) fn postgres(url_file: PathBuf, expected_url: &str) -> anyhow::Result<Self> {
        ensure!(
            url_file.is_absolute(),
            "activation URL file must be absolute"
        );
        let url_file = fs::canonicalize(url_file)?;
        let locator = Self::Postgres {
            url_file,
            identity: postgres_identity(expected_url)?,
        };
        locator.validate()?;
        Ok(locator)
    }
    pub(super) fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Sqlite { .. } => DatabaseDriver::Sqlite,
            Self::Postgres { .. } => DatabaseDriver::Postgres,
        }
    }
    fn postgres_url(&self) -> anyhow::Result<String> {
        let Self::Postgres { url_file, identity } = self else {
            anyhow::bail!("not PostgreSQL");
        };
        live_diagnostics::regular_file(url_file)?;
        let url = super::secret_from_sources("DATABASE_URL", None, Some(url_file))?
            .context("activation URL file required")?;
        ensure!(
            postgres_identity(&url)? == *identity,
            "active PostgreSQL database locator changed"
        );
        Ok(url)
    }
    fn validate(&self) -> anyhow::Result<()> {
        match self {
            Self::Sqlite { path } => {
                ensure!(path.is_absolute(), "active database path must be absolute");
                live_diagnostics::regular_file(path)?;
            }
            Self::Postgres { url_file, identity } => {
                ensure!(
                    url_file.is_absolute()
                        && identity.len() == 64
                        && identity.bytes().all(|b| b.is_ascii_hexdigit()),
                    "invalid active PostgreSQL locator"
                );
                self.postgres_url()?;
            }
        }
        Ok(())
    }
    async fn inventory(&self) -> anyhow::Result<Value> {
        use migration::MigrationSource;
        self.validate()?;
        let inv = match self {
            Self::Sqlite { path } => migration::inspect_sqlite_inventory(path).await?,
            Self::Postgres { .. } => {
                let url = self.postgres_url()?;
                let store = PrivatePostgresStore::open_existing(&url).await?;
                let result = store.migration_inventory().await;
                store.close().await;
                result?
            }
        };
        Ok(serde_json::to_value(inv)?)
    }
    fn matches_env(&self, driver: DatabaseDriver) -> anyhow::Result<bool> {
        if driver != self.driver() {
            return Ok(false);
        }
        match self {
            Self::Sqlite { path } => {
                Ok(fs::canonicalize(super::database_path()?)? == fs::canonicalize(path)?)
            }
            Self::Postgres { identity, .. } => {
                let url = super::configured_secret("DATABASE_URL")?
                    .context("active DATABASE_URL_FILE required")?;
                Ok(postgres_identity(&url)? == *identity)
            }
        }
    }
}

fn postgres_identity(value: &str) -> anyhow::Result<String> {
    let mut url =
        url::Url::parse(value).map_err(|_| anyhow::anyhow!("invalid PostgreSQL activation URL"))?;
    ensure!(
        matches!(url.scheme(), "postgres" | "postgresql")
            && url.host_str().is_some()
            && url.path().len() > 1
            && url.fragment().is_none(),
        "explicit PostgreSQL database URL required"
    );
    // SQLx connection options can override the authority/database/password.
    // Restrict automated activation to a simple explicit locator plus TLS
    // options; leave more complex operator-managed URLs on the manual path.
    ensure!(
        url.query_pairs().all(|(k, _)| matches!(
            k.as_ref(),
            "sslmode" | "sslrootcert" | "sslcert" | "sslkey" | "application_name"
        )),
        "unsupported automatic activation connection option"
    );
    url.set_password(None)
        .map_err(|_| anyhow::anyhow!("invalid PostgreSQL locator"))?;
    // The password can rotate, but database/user/connection options may not.
    Ok(hex::encode(Sha256::digest(url.as_str().as_bytes())))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Profile {
    version: u8,
    job_id: Uuid,
    locator: Locator,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    recovery_required: bool,
}

impl Profile {
    pub(super) fn id(&self) -> Uuid {
        self.job_id
    }
    pub(super) fn with_recovery(mut self) -> Self {
        self.recovery_required = true;
        self
    }
    pub(super) fn recovery_required(&self) -> bool {
        self.recovery_required
    }
    pub(super) async fn inspect(&self, root: &Path) -> anyhow::Result<Value> {
        self.validate(root)?;
        self.locator.inventory().await
    }
    // First cutover may have no persisted previous profile. Capture a
    // reversible baseline using a file-backed locator only, without storing
    // passwords or touching the source's original diagnostics directories.
    pub(super) fn capture_baseline(
        root: &Path,
        driver: DatabaseDriver,
    ) -> anyhow::Result<Option<Self>> {
        let locator = match driver {
            DatabaseDriver::Sqlite => Locator::sqlite(fs::canonicalize(super::database_path()?)?),
            DatabaseDriver::Postgres => {
                let Some(file) = optional_value("DATABASE_URL_FILE")? else {
                    return Ok(None);
                };
                let url =
                    super::configured_secret("DATABASE_URL")?.context("source URL required")?;
                match Locator::postgres(PathBuf::from(file), &url) {
                    Ok(locator) => locator,
                    Err(_) => return Ok(None), // No rollback proof for unsupported source locators.
                }
            }
        };
        let profile = Self::prepare(root, Uuid::new_v4(), locator)?;
        profile.validate(root)?;
        Ok(Some(profile))
    }
    pub(super) fn prepare(root: &Path, job_id: Uuid, locator: Locator) -> anyhow::Result<Self> {
        ensure!(!job_id.is_nil(), "invalid activation job");
        let profile = Self {
            version: 1,
            job_id,
            locator,
            recovery_required: false,
        };
        // Pre-create an isolated namespace before any database writes. Never
        // erase or reuse old diagnostics, backups or a failed job directory.
        let base = profile.directory(root);
        create_private(&base)?;
        create_private(&base.join("diagnostics"))?;
        if profile.driver() == DatabaseDriver::Sqlite {
            create_private(&base.join("backups"))?;
        }
        Ok(profile)
    }
    pub(super) fn directory(&self, root: &Path) -> PathBuf {
        root.join(format!("activation-{}", self.job_id))
    }
    pub(super) fn driver(&self) -> DatabaseDriver {
        self.locator.driver()
    }
    fn validate(&self, root: &Path) -> anyhow::Result<()> {
        ensure!(
            self.version == 1 && !self.job_id.is_nil(),
            "invalid activation profile"
        );
        live_diagnostics::private_directory(&self.directory(root))?;
        live_diagnostics::private_directory(&self.directory(root).join("diagnostics"))?;
        if self.driver() == DatabaseDriver::Sqlite {
            live_diagnostics::private_directory(&self.directory(root).join("backups"))?;
        }
        self.locator.validate()
    }
    pub(super) fn load(root: &Path) -> anyhow::Result<Option<Self>> {
        let path = root.join(ACTIVE);
        match fs::symlink_metadata(&path) {
            Ok(_) => live_diagnostics::regular_file(&path)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(16385).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 16384, "activation profile too large");
        let profile: Self = serde_json::from_slice(&bytes)?;
        // Parse status independently of target availability, so an operator
        // can still identify a held profile when the database is offline.
        ensure!(
            profile.version == 1 && !profile.job_id.is_nil(),
            "invalid activation profile"
        );
        Ok(Some(profile))
    }
    pub(super) fn public(&self) -> Value {
        json!({"jobId":self.job_id,"driver":self.driver().as_str(),"persisted":true})
    }
    pub(super) async fn verify(&self, root: &Path, report: &Value) -> anyhow::Result<()> {
        self.validate(root)?;
        let inventory = self.locator.inventory().await?;
        let discarded = inventory["discarded"]
            .as_object()
            .context("missing target session inventory")?;
        ensure!(
            discarded.values().all(|v| v.as_i64() == Some(0)),
            "target contains transient authentication rows"
        );
        if let Some(migration) = report.get("migration") {
            ensure!(
                inventory["rows"] == migration["rows"],
                "target persistent inventory differs from migration result"
            );
        } else if let Some(restored) = report.get("postgresRestore") {
            ensure!(
                inventory["rows"] == restored["rows"],
                "PostgreSQL restore persistent inventory differs"
            );
        } else {
            let restored = report.get("restore").context("missing restore report")?;
            ensure!(
                inventory["rows"]["accounts"] == restored["accounts"]
                    && inventory["rows"]["relay_devices"] == restored["devices"]
                    && inventory["rows"]["configuration_revisions"]
                        == restored["configurationRevisions"]
                    // Absent from a report of an earlier version.
                    && restored
                        .get("botsConfigurationRevisions")
                        .is_none_or(|count| {
                            inventory["rows"]["bots_configuration_revisions"] == *count
                        }),
                "target restore inventory differs"
            );
        }
        Ok(())
    }
    pub(super) fn publish(&self, root: &Path) -> anyhow::Result<()> {
        self.validate(root)?;
        let mut tmp = tempfile::NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.write_all(b"\n")?;
        tmp.as_file().sync_all()?;
        tmp.persist(root.join(ACTIVE)).map_err(|e| e.error)?;
        #[cfg(unix)]
        File::open(root)?.sync_all()?;
        Ok(())
    }
    pub(super) fn apply(&self, root: &Path, command: &mut Command) -> anyhow::Result<()> {
        self.validate(root)?;
        command.env("DATABASE_DRIVER", self.driver().as_str());
        for key in [
            "DATABASE_URL",
            "DATABASE_URL_FILE",
            "ALERA_SQLITE_PATH",
            "ALERA_SQLITE_BACKUP_DIR",
        ] {
            command.env_remove(key);
        }
        let base = self.directory(root);
        command.env("ALERA_PRIVATE_DIAGNOSTICS_DIR", base.join("diagnostics"));
        match &self.locator {
            Locator::Sqlite { path } => {
                command
                    .env("ALERA_SQLITE_PATH", path)
                    .env("ALERA_SQLITE_BACKUP_DIR", base.join("backups"));
            }
            Locator::Postgres { url_file, .. } => {
                command.env("DATABASE_URL_FILE", url_file);
            }
        }
        Ok(())
    }
    fn require_environment(
        &self,
        root: &Path,
        driver: DatabaseDriver,
        service: bool,
    ) -> anyhow::Result<()> {
        self.validate(root)?;
        ensure!(
            self.locator.matches_env(driver)?,
            "database environment differs from active supervisor profile; use private supervise"
        );
        if service {
            let base = self.directory(root);
            ensure!(
                optional_value("ALERA_PRIVATE_DIAGNOSTICS_DIR")?.map(PathBuf::from)
                    == Some(base.join("diagnostics")),
                "service diagnostics do not match active profile"
            );
            if self.driver() == DatabaseDriver::Sqlite {
                ensure!(
                    optional_value("ALERA_SQLITE_BACKUP_DIR")?.map(PathBuf::from)
                        == Some(base.join("backups")),
                    "service backup directory does not match active profile"
                );
            }
        }
        Ok(())
    }
}
fn create_private(path: &Path) -> anyhow::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    // recursive(false) is also explicit on Windows; no directory is reused.
    builder.recursive(false).create(path)?;
    live_diagnostics::private_directory(path)
}
// Call after acquiring the cooperative lock, so publication cannot race the
// old environment check. Never fall back to the original DB on error.
pub(super) fn require_active_environment(
    driver: DatabaseDriver,
    service: bool,
) -> anyhow::Result<()> {
    if let Some(root) = settings::root()? {
        if let Some(profile) = Profile::load(&root)? {
            ensure!(
                super::offline_fence::enabled()?,
                "active supervisor profile requires the offline fence"
            );
            profile.require_environment(&root, driver, service)?;
            super::supervisor_recovery::require_exposed(&root, &profile)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn postgres_locator_never_contains_password_and_rejects_overrides() {
        let a = postgres_identity("postgresql://qa:first@localhost/one").unwrap();
        assert_eq!(
            a,
            postgres_identity("postgresql://qa:second@localhost/one").unwrap()
        );
        assert_ne!(
            a,
            postgres_identity("postgresql://qa:first@localhost/two").unwrap()
        );
        assert!(postgres_identity("postgresql://qa:first@localhost/one?host=other").is_err());
        assert!(!a.contains("first"));
    }
}
