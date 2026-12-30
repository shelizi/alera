//! Shared Host setting for whether dispatched Agents reply with a concise
//! outline or the existing full report format, plus per-assignment tracking so
//! follow-up messages never repeat the format instructions.
use super::RuntimeStore;
use anyhow::Result;
use serde::{Deserialize, Serialize};

pub const REPORT_FORMAT_KEY: &str = "bots.reportFormat";

pub(super) const BOT_REPORT_FORMAT_SCHEMA: &[&str] =
    &["CREATE TABLE IF NOT EXISTS botReportFormatSent (
        assignmentId TEXT PRIMARY KEY,
        mode TEXT NOT NULL CHECK(mode IN ('outline','full')),
        sentAt TEXT NOT NULL
    );"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BotReportFormat {
    #[default]
    Outline,
    Full,
}

impl BotReportFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outline => "outline",
            Self::Full => "full",
        }
    }

    pub fn from_stored(value: &str) -> Option<Self> {
        match value.trim() {
            "outline" => Some(Self::Outline),
            "full" => Some(Self::Full),
            _ => None,
        }
    }
}

impl RuntimeStore {
    pub async fn bot_report_format(&self) -> Result<BotReportFormat> {
        let saved = self.get_metadata(REPORT_FORMAT_KEY).await?;
        Ok(saved
            .as_deref()
            .and_then(BotReportFormat::from_stored)
            .unwrap_or_default())
    }

    pub async fn set_bot_report_format(&self, format: BotReportFormat) -> Result<()> {
        sqlx::query(
            "INSERT INTO runtimeMetadata(key,value,updatedAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(key) DO UPDATE SET value=excluded.value,updatedAt=excluded.updatedAt",
        )
        .bind(REPORT_FORMAT_KEY)
        .bind(format.as_str())
        .execute(self.pool())
        .await?;
        Ok(())
    }

    pub async fn bot_report_format_sent(
        &self,
        assignment_id: &str,
    ) -> Result<Option<BotReportFormat>> {
        let mode: Option<String> =
            sqlx::query_scalar("SELECT mode FROM botReportFormatSent WHERE assignmentId=?")
                .bind(assignment_id)
                .fetch_optional(self.pool())
                .await?;
        Ok(mode.as_deref().and_then(BotReportFormat::from_stored))
    }

    pub async fn record_bot_report_format_sent(
        &self,
        assignment_id: &str,
        mode: BotReportFormat,
    ) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO botReportFormatSent(assignmentId,mode,sentAt) VALUES(?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
        )
        .bind(assignment_id)
        .bind(mode.as_str())
        .execute(self.pool())
        .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn report_format_defaults_to_outline_persists_and_tracks_assignments_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        assert_eq!(
            store.bot_report_format().await.unwrap(),
            BotReportFormat::Outline
        );

        store
            .set_bot_report_format(BotReportFormat::Full)
            .await
            .unwrap();
        assert_eq!(
            store.bot_report_format().await.unwrap(),
            BotReportFormat::Full
        );

        assert_eq!(store.bot_report_format_sent("a1").await.unwrap(), None);
        store
            .record_bot_report_format_sent("a1", BotReportFormat::Outline)
            .await
            .unwrap();
        // Subsequent writes keep the mode originally sent for this assignment.
        store
            .record_bot_report_format_sent("a1", BotReportFormat::Full)
            .await
            .unwrap();
        assert_eq!(
            store.bot_report_format_sent("a1").await.unwrap(),
            Some(BotReportFormat::Outline)
        );
    }
}
