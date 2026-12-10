//! Database selection is a startup concern. It must never be inferred from
//! a client request, and switching drivers never migrates or copies data.
use anyhow::{bail, ensure};
use sqlx::sqlite::SqliteConnectOptions;
use std::{ffi::OsStr, path::PathBuf, str::FromStr};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatabaseDriver {
    Sqlite,
    Postgres,
}

impl DatabaseDriver {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
        }
    }

    pub fn select(configured: Option<&str>, legacy_private_command: bool) -> anyhow::Result<Self> {
        let driver = match configured {
            None if legacy_private_command => Self::Sqlite,
            None => Self::Postgres,
            Some("sqlite") => Self::Sqlite,
            Some("postgres" | "postgresql") => Self::Postgres,
            Some(_) => bail!("DATABASE_DRIVER must be sqlite or postgres"),
        };
        Ok(driver)
    }

    pub fn from_env(legacy_private_command: bool) -> anyhow::Result<Self> {
        let configured = match std::env::var("DATABASE_DRIVER") {
            Ok(value) => Some(value),
            Err(std::env::VarError::NotPresent) => None,
            Err(_) => bail!("DATABASE_DRIVER must be valid UTF-8"),
        };
        Self::select(configured.as_deref(), legacy_private_command)
    }
}

/// Security policy is a separate startup choice from storage. Never fall
/// back to hosted policy when a private adapter is not implemented.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeploymentMode {
    Private,
    Hosted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StartupSelection {
    pub mode: DeploymentMode,
    pub driver: DatabaseDriver,
}

impl StartupSelection {
    pub fn select(
        mode: Option<&str>,
        driver: Option<&str>,
        legacy_private: bool,
    ) -> anyhow::Result<Self> {
        let mode = match mode {
            Some("private") => DeploymentMode::Private,
            Some("hosted") => DeploymentMode::Hosted,
            None if legacy_private || driver == Some("sqlite") => DeploymentMode::Private,
            None => DeploymentMode::Hosted,
            Some(_) => bail!("ALERA_DEPLOYMENT_MODE must be private or hosted"),
        };
        ensure!(
            !legacy_private || mode == DeploymentMode::Private,
            "private commands cannot run in hosted deployment mode"
        );
        let driver = DatabaseDriver::select(driver, mode == DeploymentMode::Private)?;
        Ok(Self { mode, driver })
    }
    pub fn from_env(legacy_private: bool) -> anyhow::Result<Self> {
        fn optional(name: &str) -> anyhow::Result<Option<String>> {
            match std::env::var(name) {
                Ok(value) => Ok(Some(value)),
                Err(std::env::VarError::NotPresent) => Ok(None),
                Err(_) => bail!("{name} must be valid UTF-8"),
            }
        }
        let mode = optional("ALERA_DEPLOYMENT_MODE")?;
        let driver = optional("DATABASE_DRIVER")?;
        Self::select(mode.as_deref(), driver.as_deref(), legacy_private)
    }
    pub fn require_supported(self) -> anyhow::Result<()> {
        match (self.mode, self.driver) {
            (DeploymentMode::Private, _) | (DeploymentMode::Hosted, DatabaseDriver::Postgres) => {
                Ok(())
            }
            (DeploymentMode::Hosted, DatabaseDriver::Sqlite) => {
                bail!("hosted SQLite adapter is not supported; refusing to start private API")
            }
        }
    }
}

/// Accept exactly one location. The private store still controls journal mode,
/// connection limits, migration ownership and explicit initialization.
pub(crate) fn sqlite_path(path: Option<&OsStr>, url: Option<&str>) -> anyhow::Result<PathBuf> {
    match (path, url) {
        (Some(_), Some(_)) => bail!("set either ALERA_SQLITE_PATH or DATABASE_URL, not both"),
        (Some(path), None) => {
            ensure!(
                !path.is_empty() && path != OsStr::new(":memory:"),
                "a persistent SQLite path is required"
            );
            Ok(PathBuf::from(path))
        }
        (None, Some(url)) => {
            ensure!(
                url.starts_with("sqlite://") && !url.contains(['?', '#']),
                "SQLite DATABASE_URL must be sqlite:// followed by a persistent file path, without options"
            );
            let options = SqliteConnectOptions::from_str(url)
                .map_err(|_| anyhow::anyhow!("invalid SQLite DATABASE_URL"))?;
            let path = options.get_filename().to_path_buf();
            ensure!(
                !path.as_os_str().is_empty()
                    && !path.to_string_lossy().contains(":memory:")
                    && !path.to_string_lossy().starts_with("file:"),
                "a persistent SQLite path is required"
            );
            Ok(path)
        }
        (None, None) => bail!("ALERA_SQLITE_PATH or SQLite DATABASE_URL is required"),
    }
}

pub(crate) fn sqlite_path_from_env() -> anyhow::Result<PathBuf> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(_) => bail!("DATABASE_URL must be valid UTF-8"),
    };
    sqlite_path(
        std::env::var_os("ALERA_SQLITE_PATH").as_deref(),
        url.as_deref(),
    )
}

/// Prevent the hosted migrator from ever adopting an initialized private DB.
pub async fn require_hosted_postgres(pool: &sqlx::PgPool) -> anyhow::Result<()> {
    let private: bool = sqlx::query_scalar("SELECT to_regnamespace('alera_private') IS NOT NULL")
        .fetch_one(pool)
        .await?;
    ensure!(
        !private,
        "refusing hosted startup on a private PostgreSQL database"
    );
    Ok(())
}

pub fn validate_postgres_url(url: &str) -> anyhow::Result<()> {
    ensure!(
        url.starts_with("postgres://") || url.starts_with("postgresql://"),
        "PostgreSQL requires a postgres:// or postgresql:// DATABASE_URL"
    );
    // Do not include a connection string (which may contain a password) in errors.
    sqlx::postgres::PgConnectOptions::from_str(url)
        .map_err(|_| anyhow::anyhow!("invalid PostgreSQL DATABASE_URL"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_explicit_drivers_are_deterministic() {
        assert_eq!(
            DatabaseDriver::select(None, false).unwrap(),
            DatabaseDriver::Postgres
        );
        assert_eq!(
            DatabaseDriver::select(None, true).unwrap(),
            DatabaseDriver::Sqlite
        );
        assert_eq!(
            DatabaseDriver::select(Some("sqlite"), false).unwrap(),
            DatabaseDriver::Sqlite
        );
        assert_eq!(
            DatabaseDriver::select(Some("postgresql"), false).unwrap(),
            DatabaseDriver::Postgres
        );
        for invalid in ["", "mysql", "auto", "SQLite"] {
            assert!(DatabaseDriver::select(Some(invalid), false).is_err());
        }
        assert_eq!(
            DatabaseDriver::select(Some("postgres"), true).unwrap(),
            DatabaseDriver::Postgres
        );
    }
    #[test]
    fn deployment_mode_and_driver_are_independent_and_fail_closed() {
        use DatabaseDriver::*;
        use DeploymentMode::*;
        for (mode, driver, legacy, expected_mode, expected_driver, supported) in [
            (None, None, false, Hosted, Postgres, true),
            (None, None, true, Private, Sqlite, true),
            (None, Some("sqlite"), false, Private, Sqlite, true),
            (Some("private"), None, false, Private, Sqlite, true),
            (Some("hosted"), None, false, Hosted, Postgres, true),
            (
                Some("private"),
                Some("postgres"),
                false,
                Private,
                Postgres,
                true,
            ),
            (None, Some("postgres"), true, Private, Postgres, true),
            (Some("hosted"), Some("sqlite"), false, Hosted, Sqlite, false),
        ] {
            let selection = StartupSelection::select(mode, driver, legacy).unwrap();
            assert_eq!(
                selection,
                StartupSelection {
                    mode: expected_mode,
                    driver: expected_driver
                }
            );
            assert_eq!(selection.require_supported().is_ok(), supported);
        }
        assert!(StartupSelection::select(Some("hosted"), None, true).is_err());
        assert!(StartupSelection::select(Some("unknown"), None, false).is_err());
        assert!(StartupSelection::select(Some("private"), Some("unknown"), false).is_err());
    }
    #[test]
    fn sqlite_location_is_explicit_and_persistent() {
        assert_eq!(
            sqlite_path(Some(OsStr::new("private.sqlite")), None).unwrap(),
            PathBuf::from("private.sqlite")
        );
        assert_eq!(
            sqlite_path(None, Some("sqlite://private.sqlite")).unwrap(),
            PathBuf::from("private.sqlite")
        );
        assert!(sqlite_path(None, Some("sqlite:///data/alera.db")).is_ok());
        assert!(sqlite_path(Some(OsStr::new("one.sqlite")), Some("sqlite://two.sqlite")).is_err());
        for invalid in [
            "postgres://user:secret@localhost/db",
            "sqlite::memory:",
            "sqlite://:memory:",
            "sqlite://file::memory:",
            "sqlite://private.sqlite?mode=memory",
            "sqlite://",
            "sqlite://private.sqlite#x",
        ] {
            let error = sqlite_path(None, Some(invalid)).unwrap_err().to_string();
            assert!(!error.contains("secret"));
        }
        assert!(sqlite_path(None, None).is_err());
        assert!(validate_postgres_url("postgresql://user:password@localhost/db").is_ok());
        assert!(validate_postgres_url("sqlite://private.sqlite").is_err());
    }
}
