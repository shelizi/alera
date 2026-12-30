//! Going back in a conversation, continuing it elsewhere, and what its tools
//! received and produced.
use super::management_session_store::find;
use super::{ManagementSessionRecord, RuntimeStore};
use crate::management_tool_detail::ManagementToolDetail;
use anyhow::{bail, Context, Result};
use serde_json::Value;

const MAX_DETAIL_BYTES: i64 = 24 * 1024 * 1024;

impl RuntimeStore {
    async fn management_message(&self, id: &str, generation: &str, cursor: i64) -> Result<i64> {
        let row: Option<(i64, String)> = sqlx::query_as(
            "SELECT sequence,eventJson FROM managementSessionHistory WHERE sessionId=? AND generation=? AND cursor=?",
        )
        .bind(id)
        .bind(generation)
        .bind(cursor)
        .fetch_optional(self.pool())
        .await?;
        let (sequence, event) = row.context("The message is no longer saved")?;
        let event: Value = serde_json::from_str(&event)?;
        if event["kind"] != "userPrompt" {
            bail!("Only a message of the user can be chosen");
        }
        Ok(sequence)
    }

    /// Takes back one message of the user and everything after it. The
    /// provider session knew all of that, so the next one starts fresh.
    pub async fn rewind_management_session(
        &self,
        id: &str,
        revision: i64,
        generation: &str,
        cursor: i64,
    ) -> Result<ManagementSessionRecord> {
        let sequence = self.management_message(id, generation, cursor).await?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query("UPDATE managementSessions SET nativeSessionId=NULL,loadSession=0,launchAttempted=0,historyEpoch=historyEpoch+1,revision=revision+1,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=? AND revision=? AND archived=0")
            .bind(id).bind(revision).execute(&mut *tx).await?;
        if result.rows_affected() != 1 {
            bail!("management_session_revision_conflict");
        }
        sqlx::query("DELETE FROM managementSessionHistory WHERE sessionId=? AND sequence>=?")
            .bind(id)
            .bind(sequence)
            .execute(&mut *tx)
            .await?;
        let record = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(record)
    }

    /// Copies everything before one message of the user, or the whole
    /// conversation, into an empty one. The source is left alone.
    pub async fn copy_management_history(
        &self,
        from: &str,
        to: &str,
        before: Option<(&str, i64)>,
    ) -> Result<()> {
        let end = match before {
            Some((generation, cursor)) => self.management_message(from, generation, cursor).await?,
            None => i64::MAX,
        };
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        if find(&mut tx, to).await?.launch_attempted {
            bail!("The new conversation was already used");
        }
        // A repeated request copies nothing twice.
        sqlx::query("INSERT OR IGNORE INTO managementSessionHistory(sessionId,generation,cursor,eventJson,bytes) SELECT ?,generation,cursor,eventJson,bytes FROM managementSessionHistory WHERE sessionId=? AND sequence<? ORDER BY sequence")
            .bind(to).bind(from).bind(end).execute(&mut *tx).await?;
        sqlx::query("INSERT OR IGNORE INTO managementToolDetails(sessionId,generation,toolCallId,detailJson,bytes) SELECT ?,generation,toolCallId,detailJson,bytes FROM managementToolDetails WHERE sessionId=? ORDER BY sequence")
            .bind(to).bind(from).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Keeps the latest state of each tool call, newest calls first.
    pub async fn save_management_tool_details(
        &self,
        id: &str,
        generation: &str,
        details: &[(String, ManagementToolDetail)],
    ) -> Result<()> {
        if details.is_empty() {
            return Ok(());
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        for (call, detail) in details {
            let raw = serde_json::to_string(detail)?;
            sqlx::query("INSERT INTO managementToolDetails(sessionId,generation,toolCallId,detailJson,bytes) VALUES(?,?,?,?,?) ON CONFLICT(sessionId,generation,toolCallId) DO UPDATE SET detailJson=excluded.detailJson,bytes=excluded.bytes")
                .bind(id).bind(generation).bind(call).bind(&raw).bind(raw.len() as i64).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM managementToolDetails WHERE sessionId=? AND sequence IN (SELECT sequence FROM (SELECT sequence,SUM(bytes) OVER(ORDER BY sequence DESC) AS retained FROM managementToolDetails WHERE sessionId=?) WHERE retained>?)")
            .bind(id).bind(id).bind(MAX_DETAIL_BYTES).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn management_tool_detail(
        &self,
        id: &str,
        generation: &str,
        call: &str,
    ) -> Result<Option<ManagementToolDetail>> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT detailJson FROM managementToolDetails WHERE sessionId=? AND generation=? AND toolCallId=?",
        )
        .bind(id)
        .bind(generation)
        .bind(call)
        .fetch_optional(self.pool())
        .await?;
        Ok(raw.map(|raw| serde_json::from_str(&raw)).transpose()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{management_acp::ManagementProvider, runtime::ManagementStoredEvent};
    use serde_json::json;

    #[tokio::test]
    async fn management_messages_are_taken_back_or_continued_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let [chat, fork, generation] = [0; 3].map(|_| uuid::Uuid::new_v4().to_string());
        for id in [&chat, &fork] {
            store
                .create_management_session(id, ManagementProvider::Claude, "Chat", true)
                .await
                .unwrap();
        }
        store
            .begin_management_native_open(&chat, &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&chat, &generation, "native", true)
            .await
            .unwrap();
        let events: Vec<_> = ["one", "two"]
            .iter()
            .enumerate()
            .flat_map(|(i, text)| {
                let cursor = i as i64 * 2 + 1;
                [
                    (cursor, json!({"kind":"userPrompt","text":text})),
                    (cursor + 1, json!({"kind":"promptFinished"})),
                ]
            })
            .map(|(cursor, event)| ManagementStoredEvent { cursor, event })
            .collect();
        store
            .append_management_history(&chat, &generation, &events)
            .await
            .unwrap();
        let mut detail = ManagementToolDetail::default();
        for output in ["first", "second"] {
            detail.output = Some(output.into());
            store
                .save_management_tool_details(
                    &chat,
                    &generation,
                    &[("call".into(), detail.clone())],
                )
                .await
                .unwrap();
        }
        assert!(store
            .copy_management_history(&chat, &fork, Some((&generation, 4)))
            .await
            .is_err());
        for _ in 0..2 {
            store
                .copy_management_history(&chat, &fork, Some((&generation, 3)))
                .await
                .unwrap();
        }
        let page = store.management_history_page(&fork, 0, 9).await.unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(
            store
                .management_tool_detail(&fork, &generation, "call")
                .await
                .unwrap(),
            Some(detail)
        );
        assert!(store
            .rewind_management_session(&chat, 5, &generation, 3)
            .await
            .is_err());
        let record = store
            .rewind_management_session(&chat, 0, &generation, 3)
            .await
            .unwrap();
        assert_eq!((record.history_epoch, record.revision), (1, 1));
        assert!(record.native_session_id.is_none() && !record.launch_attempted);
        let page = store.management_history_page(&chat, 0, 9).await.unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert!(store
            .rewind_management_session(&chat, 1, &generation, 3)
            .await
            .is_err());
        // The copied messages stay readable once the new Agent starts.
        let next = uuid::Uuid::new_v4().to_string();
        store
            .begin_management_native_open(&fork, &next, None)
            .await
            .unwrap();
        assert!(store
            .copy_management_history(&chat, &fork, None)
            .await
            .is_err());
    }
}
