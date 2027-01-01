//! Immutable operator-provisioned maintenance plan and locator binding.
use super::super::{
    configured_secret, database_path, live_diagnostics, migration, optional_value, postgres_restore,
};
use super::Request;
use crate::{database::DatabaseDriver, private_postgres_store::PrivatePostgresStore};
use anyhow::{ensure, Context};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub(super) enum Connection {
    Sqlite(PathBuf),
    Postgres(String),
}
impl Connection {
    fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Sqlite(_) => DatabaseDriver::Sqlite,
            Self::Postgres(_) => DatabaseDriver::Postgres,
        }
    }
    fn identity(&self) -> String {
        match self {
            Self::Sqlite(path) => format!("sqlite:{}", path.display()),
            Self::Postgres(url) => {
                // Bind database locator, user and connection options, not the
                // password. URL validation rejects embedded query passwords.
                #[allow(clippy::expect_used)] // `Connection` only holds validated URLs.
                let mut url = url::Url::parse(url).expect("validated postgres URL");
                let _ = url.set_password(None);
                url.to_string()
            }
        }
    }
}
pub(super) enum Destination {
    Migrate(Connection),
    Restore(PathBuf),
    RestorePostgres(postgres_restore::Plan),
}
pub(super) struct Plan {
    pub(super) source: Connection,
    pub(super) destination: Destination,
}
fn sqlite(path: PathBuf) -> anyhow::Result<Connection> {
    live_diagnostics::regular_file(&path)?;
    Ok(Connection::Sqlite(fs::canonicalize(path)?))
}
fn postgres(value: String) -> anyhow::Result<Connection> {
    let url = url::Url::parse(&value).map_err(|_| anyhow::anyhow!("invalid PostgreSQL URL"))?;
    ensure!(
        matches!(url.scheme(), "postgres" | "postgresql")
            && url.host_str().is_some()
            && url.path().len() > 1,
        "explicit PostgreSQL database URL required"
    );
    ensure!(
        url.query_pairs()
            .all(|(k, _)| !k.eq_ignore_ascii_case("password")),
        "use PostgreSQL URL userinfo for password"
    );
    Ok(Connection::Postgres(value))
}
impl Plan {
    pub(super) fn from_env(
        driver: DatabaseDriver,
        request: &Request,
        root: &Path,
    ) -> anyhow::Result<Self> {
        let source = match driver {
            DatabaseDriver::Sqlite => sqlite(database_path()?)?,
            DatabaseDriver::Postgres => {
                postgres(configured_secret("DATABASE_URL")?.context("source URL required")?)?
            }
        };
        let destination = match request {
            Request::Migrate => Destination::Migrate(match driver {
                DatabaseDriver::Sqlite => {
                    let path = PathBuf::from(
                        optional_value("ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE")?
                            .context("configured target required")?,
                    );
                    ensure!(path.is_absolute(), "target must use absolute path");
                    live_diagnostics::regular_file(&path)?;
                    postgres(
                        super::super::secret_from_sources(
                            "ALERA_WEB_ADMIN_TARGET_POSTGRES_URL",
                            None,
                            Some(&path),
                        )?
                        .context("target URL required")?,
                    )?
                }
                DatabaseDriver::Postgres => {
                    let path = PathBuf::from(
                        optional_value("ALERA_WEB_ADMIN_TARGET_SQLITE_PATH")?
                            .context("configured target required")?,
                    );
                    ensure!(path.is_absolute(), "target must use absolute path");
                    sqlite(path)?
                }
            }),
            Request::Restore { backup_id } => {
                if driver == DatabaseDriver::Postgres {
                    return Ok(Self {
                        source,
                        destination: Destination::RestorePostgres(
                            postgres_restore::Plan::from_env(backup_id)?,
                        ),
                    });
                }
                let Connection::Sqlite(source_path) = &source else {
                    anyhow::bail!("SQLite required");
                };
                let backup = if let Some(id) = backup_id.strip_prefix("manual:") {
                    let id = Uuid::parse_str(id)?;
                    ensure!(!id.is_nil(), "invalid backup id");
                    root.join("manual-backups")
                        .join(format!("backup-{id}.sqlite"))
                } else if let Some(id) = backup_id.strip_prefix("scheduled:") {
                    super::super::backup_schedule::resolve_snapshot(source_path, id)?
                } else {
                    anyhow::bail!("invalid backup identifier")
                };
                live_diagnostics::regular_file(&backup)?;
                let backup = fs::canonicalize(backup)?;
                ensure!(
                    &backup != source_path,
                    "backup must differ from active source"
                );
                Destination::Restore(backup)
            }
        };
        Ok(Self {
            source,
            destination,
        })
    }
    pub(super) fn target_driver(&self) -> DatabaseDriver {
        match &self.destination {
            Destination::Migrate(target) => target.driver(),
            Destination::Restore(_) => DatabaseDriver::Sqlite,
            Destination::RestorePostgres(_) => DatabaseDriver::Postgres,
        }
    }
    pub(super) fn binding(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"alera-maintenance-v1\0");
        hash.update(self.source.identity());
        hash.update([0]);
        match &self.destination {
            Destination::Migrate(target) => {
                hash.update(b"migrate\0");
                hash.update(target.identity());
            }
            Destination::Restore(path) => {
                hash.update(b"restore\0");
                hash.update(path.to_string_lossy().as_bytes());
            }
            Destination::RestorePostgres(plan) => {
                hash.update(b"restore-postgres\0");
                hash.update(plan.binding().as_bytes());
            }
        }
        hex::encode(hash.finalize())
    }
    pub(super) async fn migrate(&self, target: &Connection, dry: bool) -> anyhow::Result<Value> {
        let report = match (&self.source, target) {
            (Connection::Sqlite(path), Connection::Postgres(url)) => {
                let store = PrivatePostgresStore::open_existing(url).await?;
                let report = migration::sqlite_to_postgres(path, &store, dry).await;
                store.close().await;
                report?
            }
            (Connection::Postgres(url), Connection::Sqlite(path)) => {
                let store = PrivatePostgresStore::open_existing(url).await?;
                let report = migration::postgres_to_sqlite(&store, path, dry).await;
                store.close().await;
                report?
            }
            _ => anyhow::bail!("invalid migration direction"),
        };
        Ok(serde_json::to_value(report)?)
    }
}
