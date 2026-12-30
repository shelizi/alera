//! How many Agents a Bot may have at work at the same time.
use super::RuntimeStore;
use anyhow::{ensure, Result};
use sqlx::SqliteConnection;

/// None is no limit.
pub type BotWorkerLimit = Option<i64>;

pub const BOT_WORKER_LIMIT: BotWorkerLimit = Some(4);
const ALLOWED: [i64; 4] = [2, 4, 6, 8];
const LIMIT_KEY: &str = "bots.workersAtOnce";
const UNLIMITED: &str = "unlimited";

pub(super) async fn worker_limit(connection: &mut SqliteConnection) -> Result<BotWorkerLimit> {
    let saved: Option<String> = sqlx::query_scalar("SELECT value FROM runtimeMetadata WHERE key=?")
        .bind(LIMIT_KEY)
        .fetch_optional(connection)
        .await?;
    if saved.as_deref() == Some(UNLIMITED) {
        return Ok(None);
    }
    let known = saved.and_then(|limit| limit.parse().ok());
    Ok(known
        .filter(|limit| ALLOWED.contains(limit))
        .or(BOT_WORKER_LIMIT))
}

impl RuntimeStore {
    /// One limit for all Bots, counted for each of them.
    pub async fn bot_worker_limit(&self) -> Result<BotWorkerLimit> {
        let mut connection = self.pool().acquire().await?;
        worker_limit(&mut connection).await
    }

    pub async fn set_bot_worker_limit(&self, limit: BotWorkerLimit) -> Result<()> {
        ensure!(
            limit.is_none_or(|limit| ALLOWED.contains(&limit)),
            "Choose 2, 4, 6 or 8 workers, or no limit."
        );
        let value = limit.map_or(UNLIMITED.to_owned(), |limit| limit.to_string());
        sqlx::query("INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt")
            .bind(LIMIT_KEY)
            .bind(value)
            .execute(self.pool())
            .await?;
        Ok(())
    }
}
