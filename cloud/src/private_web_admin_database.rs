//! Read-only cross-driver preparation for Web Admin. Target locations are
//! provisioned by the local operator, never supplied by a browser.
use super::super::{migration, optional_value, secret_from_sources, storage::PrivateStore};
use crate::database::DatabaseDriver;
use anyhow::ensure;
use axum::{http::StatusCode, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::PathBuf, time::Duration};
use tokio::sync::Semaphore;

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone)]
pub(super) enum Target {
    Sqlite(PathBuf),
    PostgresUrlFile(PathBuf),
}

impl Target {
    fn driver(&self) -> DatabaseDriver {
        match self {
            Self::Sqlite(_) => DatabaseDriver::Sqlite,
            Self::PostgresUrlFile(_) => DatabaseDriver::Postgres,
        }
    }

    async fn inspect(&self) -> anyhow::Result<bool> {
        match self {
            Self::Sqlite(path) => migration::inspect_sqlite_target(path).await,
            Self::PostgresUrlFile(path) => {
                let url =
                    secret_from_sources("ALERA_WEB_ADMIN_TARGET_POSTGRES_URL", None, Some(path))?
                        .ok_or_else(|| anyhow::anyhow!("target connection file required"))?;
                migration::inspect_postgres_target(&url).await
            }
        }
    }
}

fn other(driver: DatabaseDriver) -> DatabaseDriver {
    match driver {
        DatabaseDriver::Sqlite => DatabaseDriver::Postgres,
        DatabaseDriver::Postgres => DatabaseDriver::Sqlite,
    }
}

pub(super) struct DatabaseAdmin {
    current: DatabaseDriver,
    target: Option<Target>,
    preflight_slot: Semaphore,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Preflight {
    target_driver: String,
}

impl DatabaseAdmin {
    pub(super) async fn queue_preflight<S: PrivateStore>(
        &self,
        store: &S,
    ) -> Result<(), StatusCode> {
        let result = self
            .preflight(
                store,
                Preflight {
                    target_driver: other(self.current).as_str().into(),
                },
            )
            .await?;
        if result.0["preflightPassed"] == true {
            Ok(())
        } else {
            Err(StatusCode::CONFLICT)
        }
    }

    pub(super) fn new(current: DatabaseDriver, target: Option<Target>) -> anyhow::Result<Self> {
        ensure!(
            target.as_ref().is_none_or(|t| t.driver() == other(current)),
            "invalid cross-driver target"
        );
        Ok(Self {
            current,
            target,
            preflight_slot: Semaphore::new(1),
        })
    }

    pub(super) fn from_env(current: DatabaseDriver) -> anyhow::Result<Self> {
        // Do not accept a password-bearing URL in a process environment value.
        ensure!(
            std::env::var_os("ALERA_WEB_ADMIN_TARGET_POSTGRES_URL").is_none(),
            "use ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE"
        );
        let path = |name| -> anyhow::Result<Option<PathBuf>> {
            let path = optional_value(name)?.map(PathBuf::from);
            ensure!(
                path.as_ref().is_none_or(|p| p.is_absolute()),
                "{name} must be an absolute path"
            );
            Ok(path)
        };
        let target = match other(current) {
            DatabaseDriver::Sqlite => {
                path("ALERA_WEB_ADMIN_TARGET_SQLITE_PATH")?.map(Target::Sqlite)
            }
            DatabaseDriver::Postgres => {
                path("ALERA_WEB_ADMIN_TARGET_POSTGRES_URL_FILE")?.map(Target::PostgresUrlFile)
            }
        };
        Self::new(current, target)
    }

    pub(super) fn describe(&self) -> Value {
        json!({
            "currentDriver":self.current.as_str(),
            "targetDriver":other(self.current).as_str(),
            "targetConfigured":self.target.is_some(),
            "postgresRestoreTargetConfigured":self.current==DatabaseDriver::Postgres&&super::super::postgres_restore::configured(),
            "scope":"webAdminDatabase",
            "requiresOfflineMigration":true,
            "maintenanceFenceEnabled":super::super::offline_fence::enabled().unwrap_or(false),
            "webExecutionSupported":false,
            "requiresSignIn":true
        })
    }

    pub(super) async fn preflight<S: PrivateStore>(
        &self,
        store: &S,
        request: Preflight,
    ) -> Result<Json<Value>, StatusCode> {
        if request.target_driver != other(self.current).as_str() || store.driver() != self.current {
            return Err(StatusCode::BAD_REQUEST);
        }
        let _slot = self
            .preflight_slot
            .try_acquire()
            .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        let observed = chrono::Utc::now().timestamp();
        let source = tokio::time::timeout(CHECK_TIMEOUT, store.migration_inventory()).await;
        let (source_state, source_inventory) = match source {
            Ok(Ok(value)) => ("ready", Some(value)),
            Ok(Err(_)) => ("unavailableOrInvalidSchema", None),
            Err(_) => ("timeout", None),
        };
        let target_state = match (&self.target, source_inventory.is_some()) {
            (None, _) => "notConfigured",
            (Some(_), false) => "notChecked",
            (Some(target), true) => {
                match tokio::time::timeout(CHECK_TIMEOUT, target.inspect()).await {
                    Ok(Ok(true)) => "empty",
                    Ok(Ok(false)) => "notEmpty",
                    Ok(Err(_)) => "unavailableOrInvalidSchema",
                    Err(_) => "timeout",
                }
            }
        };
        // No DSN, file path, database error, row contents or credentials.
        // Separate read snapshots are observational, never a migration lock.
        Ok(Json(json!({
            "sourceDriver":self.current.as_str(),
            "targetDriver":other(self.current).as_str(),
            "observedAt":observed,
            "sourceState":source_state,
            "sourceInventory":source_inventory,
            "targetState":target_state,
            "preflightPassed":source_state == "ready" && target_state == "empty",
            "readOnly":true,
            "requiresOfflineMigration":true,
            "requiresSignIn":true,
            "webExecutionSupported":false,
        })))
    }
}
