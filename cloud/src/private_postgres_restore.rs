//! Offline PostgreSQL archive restoration into an operator-provisioned,
//! separate, uninitialized candidate. Never exposes the candidate before
//! exact migration-ledger validation and session/device sanitization.
use super::{
    configured_secret, live_diagnostics, migration::MigrationSource, optional_value,
    postgres_backup, postgres_backup_tool::Connection, secret_from_sources,
};
use crate::private_postgres_store::PrivatePostgresStore;
use anyhow::{ensure, Context};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection as _, PgConnection};
use std::{
    fs,
    path::PathBuf,
    time::Duration,
};

const TARGET_FILE: &str = "ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL_FILE";

pub(super) struct Plan {
    id: String,
    archive_binding: String,
    target_file: PathBuf,
    target_url: String,
    target_identity: String,
}
pub(super) fn configured() -> bool {
    optional_value(TARGET_FILE).ok().flatten().is_some()
}
impl Plan {
    pub(super) fn from_env(id: &str) -> anyhow::Result<Self> {
        let source =
            configured_secret("DATABASE_URL")?.context("source PostgreSQL URL required")?;
        let source = Connection::parse(&source)?;
        let target_file = PathBuf::from(
            optional_value(TARGET_FILE)?
                .context("independent PostgreSQL restore URL file required")?,
        );
        ensure!(
            target_file.is_absolute(),
            "restore target URL file must be absolute"
        );
        live_diagnostics::regular_file(&target_file)?;
        let target_file = fs::canonicalize(target_file)?;
        let target_url = secret_from_sources(
            "ALERA_WEB_ADMIN_RESTORE_POSTGRES_URL",
            None,
            Some(&target_file),
        )?
        .context("restore URL file empty")?;
        let target = Connection::parse(&target_url)?;
        ensure!(
            target.database() != source.database(),
            "restore target must have a different database name"
        );
        let archive_binding = postgres_backup::restore_binding(id)?;
        let mut locator =
            url::Url::parse(&target_url).map_err(|_| anyhow::anyhow!("invalid restore locator"))?;
        locator
            .set_password(None)
            .map_err(|_| anyhow::anyhow!("invalid restore locator"))?;
        let target_identity = hex::encode(Sha256::digest(locator.as_str().as_bytes()));
        Ok(Self {
            id: id.into(),
            archive_binding,
            target_file,
            target_url,
            target_identity,
        })
    }
    pub(super) fn binding(&self) -> String {
        format!(
            "{}:{}:{}",
            self.archive_binding,
            self.target_file.to_string_lossy(),
            self.target_identity
        )
    }
    pub(super) fn locator(&self) -> anyhow::Result<super::supervisor_profile::Locator> {
        super::supervisor_profile::Locator::postgres(self.target_file.clone(), &self.target_url)
    }
    pub(super) async fn require_empty(&self) -> anyhow::Result<()> {
        // Query only PostgreSQL catalogs, never initialize the candidate or
        // issue DROP/TRUNCATE. Reject any application schema or object,
        // including an already initialized (but empty) Relay database.
        let result=tokio::time::timeout(Duration::from_secs(15),async {
            let expected=Connection::parse(&self.target_url)?;
            let mut conn=PgConnection::connect(&self.target_url).await?;
            let mut tx=conn.begin().await?;
            sqlx::query("SET TRANSACTION READ ONLY").execute(&mut *tx).await?;
            let (name,empty):(String,bool)=sqlx::query_as(
                "SELECT current_database()::text, NOT (EXISTS(SELECT 1 FROM pg_catalog.pg_namespace WHERE nspname NOT IN ('pg_catalog','information_schema','public') AND nspname NOT LIKE 'pg_%') OR EXISTS(SELECT 1 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace WHERE n.nspname='public') OR EXISTS(SELECT 1 FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace WHERE n.nspname='public') OR EXISTS(SELECT 1 FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid=t.typnamespace WHERE n.nspname='public') OR EXISTS(SELECT 1 FROM pg_catalog.pg_extension WHERE extname <> 'plpgsql'))"
            ).fetch_one(&mut *tx).await?;
            ensure!(name==expected.database()&&empty,"restore destination must be a blank dedicated PostgreSQL database");
            tx.rollback().await?;
            conn.close().await?;
            Ok::<_,anyhow::Error>(())
        }).await;
        match result {
            Ok(Ok(())) => Ok(()),
            _ => anyhow::bail!("restore target is unavailable or not a blank dedicated database"),
        }
    }
    pub(super) async fn restore(&self) -> anyhow::Result<Value> {
        self.require_empty().await?;
        let archive = postgres_backup::restore_archive(
            self.id.clone(),
            self.archive_binding.clone(),
            self.target_url.clone(),
        )
        .await?;
        // The restored schema is not a serving database yet. Check canonical
        // migration history before mutation, then revoke every transient grant
        // and disable device permissions in a single guarded transaction.
        let store = PrivatePostgresStore::open_existing(&self.target_url).await?;
        let result=async {
            let before=serde_json::to_value(store.migration_inventory().await?)?;
            let mut tx=store.write().await?;
            for statement in [
                "DELETE FROM relay_issued_grants",
                "DELETE FROM mobile_enrollments",
                "DELETE FROM refresh_tokens",
                "DELETE FROM refresh_token_families",
                "DELETE FROM auth_transactions",
                "DELETE FROM relay_used_grants",
                "DELETE FROM external_oauth_requests",
                "DELETE FROM external_oauth_codes",
                "DELETE FROM external_oauth_refresh_tokens",
                "DELETE FROM external_oauth_grants",
                "UPDATE relay_devices SET relay_enabled=false,mcp_access='off'",
            ]{sqlx::query(statement).execute(&mut *tx).await?;}
            tx.commit().await?;
            let after=serde_json::to_value(store.migration_inventory().await?)?;
            ensure!(before["rows"]==after["rows"],"restore persistent row counts changed during sanitization");
            ensure!(after["discarded"].as_object().is_some_and(|rows|rows.values().all(|v|v.as_i64()==Some(0))),"restored transient rows remain");
            let enabled:i64=sqlx::query_scalar("SELECT count(*) FROM relay_devices WHERE relay_enabled OR mcp_access <> 'off'").fetch_one(store.pool()).await?;
            ensure!(enabled==0,"restored device permissions remain enabled");
            Ok::<_,anyhow::Error>(json!({"archive":archive,"rows":after["rows"],"discarded":before["discarded"],"requiresSignIn":true,"requiresDeviceApproval":true,"requiresAccountReview":true,"restoreExecutionVerified":true}))
        }.await;
        store.close().await;
        result.map_err(|_| {
            anyhow::anyhow!(
                "restored PostgreSQL candidate requires offline schema and authorization review"
            )
        })
    }
}

pub(super) async fn preflight(id: &str) -> anyhow::Result<()> {
    let plan = Plan::from_env(id)?;
    plan.require_empty().await
}
