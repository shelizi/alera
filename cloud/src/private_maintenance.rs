//! Bounded private SQLite retention. Live token-family replay evidence and
//! device ownership/revocation records are never evicted to reclaim space.
use crate::sqlite_store::SqliteStore;
use chrono::Utc;
use std::time::Duration;
use tokio::task::JoinHandle;

const BATCH: i64 = 256;
const RETENTION_SECONDS: i64 = 30 * 86400;
const INTERVAL: Duration = Duration::from_secs(60);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Cleanup {
    pub(crate) transactions: u64,
    pub(crate) enrollments: u64,
    pub(crate) issued_grants: u64,
    pub(crate) used_grants: u64,
    pub(crate) retired_families: u64,
    pub(crate) removed_tokens: u64,
    pub(crate) removed_families: u64,
}

pub(crate) async fn run_once(store: &SqliteStore, now: i64) -> Result<Cleanup, sqlx::Error> {
    let cutoff = now.saturating_sub(RETENTION_SECONDS);
    // One short bounded writer transaction per pass. Expired grant IDs can
    // be removed at expiry (verifiers require exp > now). Never delete used
    // refresh tokens based on their individual inactivity expiry: replay of
    // an old token must still revoke its otherwise live family.
    let mut tx = store.pool().begin_with("BEGIN IMMEDIATE").await?;
    let transactions = sqlx::query("DELETE FROM auth_transactions WHERE id IN (SELECT id FROM auth_transactions WHERE expires_at<=? ORDER BY expires_at LIMIT ?)")
        .bind(now).bind(BATCH).execute(&mut *tx).await?.rows_affected();
    let enrollments = sqlx::query("DELETE FROM mobile_enrollments WHERE code_hash IN (SELECT code_hash FROM mobile_enrollments WHERE expires_at<=? ORDER BY expires_at LIMIT ?)")
        .bind(now).bind(BATCH).execute(&mut *tx).await?.rows_affected();
    let issued_grants = sqlx::query("DELETE FROM relay_issued_grants WHERE jti IN (SELECT jti FROM relay_issued_grants WHERE expires_at<=? ORDER BY expires_at LIMIT ?)")
        .bind(now).bind(BATCH).execute(&mut *tx).await?.rows_affected();
    let used_grants = sqlx::query("DELETE FROM relay_used_grants WHERE jti IN (SELECT jti FROM relay_used_grants WHERE expires_at<=? ORDER BY expires_at LIMIT ?)")
        .bind(now).bind(BATCH).execute(&mut *tx).await?.rows_affected();

    // Irreversibly retire expired or revoked identities first. Preserve a
    // terminal marker while deleting token rows across multiple passes.
    // The active-token predicate matches authenticate()/require_live().
    let retired_families = sqlx::query("UPDATE refresh_token_families SET revoked_at=?,revoke_reason='maintenance_inactive' WHERE id IN (
        SELECT f.id FROM refresh_token_families f
        JOIN accounts a ON a.id=f.account_id
        JOIN relay_devices d ON d.account_id=f.account_id AND d.kind=f.client_kind AND d.id=f.client_id
        WHERE f.revoked_at IS NULL AND (f.absolute_expires_at<=? OR a.revoked_at IS NOT NULL OR d.revoked_at IS NOT NULL
          OR NOT EXISTS (SELECT 1 FROM refresh_tokens t WHERE t.family_id=f.id AND t.used_at IS NULL AND t.inactivity_expires_at>?))
        LIMIT ?)")
        .bind(now).bind(now).bind(now).bind(BATCH).execute(&mut *tx).await?.rows_affected();

    // Only previously retired families, past retention, qualify. Delete
    // individual tokens in batches before removing empty parents, avoiding
    // a huge cascading deletion for a long-lived refresh chain.
    let removed_tokens = sqlx::query(
        "DELETE FROM refresh_tokens WHERE id IN (
        SELECT t.id FROM refresh_token_families f JOIN refresh_tokens t ON t.family_id=f.id
        WHERE f.revoked_at<=? ORDER BY f.revoked_at LIMIT ?)",
    )
    .bind(cutoff)
    .bind(BATCH)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let removed_families = sqlx::query(
        "DELETE FROM refresh_token_families WHERE id IN (
        SELECT f.id FROM refresh_token_families f WHERE f.revoked_at<=?
        AND NOT EXISTS (SELECT 1 FROM refresh_tokens t WHERE t.family_id=f.id)
        AND NOT EXISTS (SELECT 1 FROM relay_issued_grants g WHERE g.family_id=f.id)
        AND NOT EXISTS (SELECT 1 FROM mobile_enrollments e WHERE e.family_id=f.id)
        ORDER BY f.revoked_at LIMIT ?)",
    )
    .bind(cutoff)
    .bind(BATCH)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    // External grants follow the same rule: retire first, forget later.
    for statement in crate::external_oauth::CLEANUP {
        sqlx::query(statement)
            .bind(now)
            .bind(cutoff)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Cleanup {
        transactions,
        enrollments,
        issued_grants,
        used_grants,
        retired_families,
        removed_tokens,
        removed_families,
    })
}

pub(crate) fn spawn(store: SqliteStore) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval =
            tokio::time::interval_at(tokio::time::Instant::now() + INTERVAL, INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            match run_once(&store, Utc::now().timestamp()).await {
                Ok(counts) => tracing::debug!(?counts, "private retention pass completed"),
                Err(_) => {
                    tracing::warn!("private retention pass failed; will retry on next interval")
                }
            }
        }
    })
}

#[cfg(test)]
#[path = "private_maintenance_tests.rs"]
mod tests;
