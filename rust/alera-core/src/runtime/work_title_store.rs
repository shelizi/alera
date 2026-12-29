//! What work is called. A title given together with a message waits here until
//! the Agent reads that message, because until then it does something else.
use super::{
    bot_assignment_models::BotAssignment,
    bot_assignment_store::{find, title},
    room_store::RoomDelivery,
    store::format_timestamp,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

const KEEP_DAYS: i64 = 30;

pub(super) const WORK_TITLE_TABLES: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS pendingWorkTitles (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        tabId TEXT,
        assignmentId TEXT,
        messageId TEXT,
        text TEXT NOT NULL,
        title TEXT NOT NULL,
        createdAt TEXT NOT NULL
    );",
    // What the work was called when this was said, when it is another work now.
    "CREATE TABLE IF NOT EXISTS assignmentEventTitles (
        messageId TEXT PRIMARY KEY REFERENCES roomMessages(id) ON DELETE CASCADE,
        title TEXT NOT NULL
    );",
];

/// Who gets the message: an Agent in a tab, or a Bot that does this work.
#[derive(Clone, Copy, Debug)]
pub enum TitledWork<'a> {
    Tab(&'a str),
    OfBot(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingWorkTitle {
    pub id: i64,
    pub assignment_id: Option<String>,
    pub message_id: Option<String>,
    pub text: String,
    pub title: String,
    pub given: TitleGiven,
}

/// How far the message with the title is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleGiven {
    /// It still waits in Alera.
    NotYet,
    /// It was handed to the Agent, which may not have read it.
    Handed,
    Answered,
    /// It never arrives.
    Never,
}

type PendingRow = (
    i64,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
);

impl RuntimeStore {
    pub async fn await_work_title(
        &self,
        work: TitledWork<'_>,
        message: Option<&str>,
        text: &str,
        title: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let (tab, assignment) = match work {
            TitledWork::Tab(tab) => (Some(tab), None),
            TitledWork::OfBot(assignment) => (None, Some(assignment)),
        };
        sqlx::query("DELETE FROM pendingWorkTitles WHERE createdAt<?")
            .bind(format_timestamp(now - Duration::days(KEEP_DAYS)))
            .execute(self.pool())
            .await?;
        sqlx::query("INSERT INTO pendingWorkTitles(tabId,assignmentId,messageId,text,title,createdAt) VALUES(?,?,?,?,?,?)")
            .bind(tab)
            .bind(assignment)
            .bind(message)
            .bind(text)
            .bind(title)
            .bind(format_timestamp(now))
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// In the order in which the messages were written.
    pub async fn pending_work_titles(&self, tab: &str) -> Result<Vec<PendingWorkTitle>> {
        self.titles_where("p.tabId=?", Some(tab)).await
    }

    pub async fn pending_titles_of_bots(&self) -> Result<Vec<PendingWorkTitle>> {
        self.titles_where("p.assignmentId IS NOT NULL", None).await
    }

    async fn titles_where(&self, which: &str, of: Option<&str>) -> Result<Vec<PendingWorkTitle>> {
        let sql = format!("SELECT p.id,p.assignmentId,p.messageId,p.text,p.title,CASE WHEN p.messageId IS NOT NULL AND m.id IS NULL THEN 'gone' ELSE m.delivery END FROM pendingWorkTitles p LEFT JOIN roomMessages m ON m.id=p.messageId WHERE {which} ORDER BY p.id");
        let mut query = sqlx::query_as::<_, PendingRow>(sqlx::AssertSqlSafe(sql));
        if let Some(of) = of {
            query = query.bind(of);
        }
        let rows = query.fetch_all(self.pool()).await?;
        let given = |delivery: Option<&str>| {
            let Some(delivery) = delivery else {
                return TitleGiven::Handed;
            };
            match serde_json::from_value(serde_json::json!(delivery)) {
                Ok(RoomDelivery::Queued | RoomDelivery::Sending) => TitleGiven::NotYet,
                Ok(RoomDelivery::Answered | RoomDelivery::Interrupted) => TitleGiven::Answered,
                Ok(RoomDelivery::Failed | RoomDelivery::Cancelled) | Err(_) => TitleGiven::Never,
                Ok(_) => TitleGiven::Handed,
            }
        };
        Ok(rows
            .into_iter()
            .map(
                |(id, assignment_id, message_id, text, title, delivery)| PendingWorkTitle {
                    id,
                    assignment_id,
                    message_id,
                    text,
                    title,
                    given: given(delivery.as_deref()),
                },
            )
            .collect())
    }

    pub async fn settle_work_titles(&self, ids: &[i64]) -> Result<()> {
        sqlx::query("DELETE FROM pendingWorkTitles WHERE id IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(ids)?)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// `other_work` says that the Agent does something else now. What it said
    /// about the work before keeps the name of that work. None when the name
    /// is the same or the work is gone.
    pub async fn name_assignment(
        &self,
        id: &str,
        name: &str,
        other_work: bool,
        now: DateTime<Utc>,
    ) -> Result<Option<BotAssignment>> {
        let name = title(Some(name), "");
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let Some(old) = find(&mut tx, id).await? else {
            return Ok(None);
        };
        if name.is_empty() || old.title == name {
            return Ok(None);
        }
        if other_work {
            sqlx::query("INSERT OR IGNORE INTO assignmentEventTitles(messageId,title) SELECT id,?1 FROM roomMessages WHERE assignmentId=?2 AND event IS NOT NULL")
                .bind(&old.title)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("UPDATE botAssignments SET title=?,updatedAt=? WHERE id=?")
            .bind(&name)
            .bind(format_timestamp(now.max(old.updated_at)))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        let item = find(&mut tx, id).await?;
        tx.commit().await?;
        Ok(item)
    }

    /// What the work was called, for each of these messages about another work.
    pub async fn earlier_work_titles(&self, messages: &[&str]) -> Result<HashMap<String, String>> {
        if messages.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT messageId,title FROM assignmentEventTitles WHERE messageId IN (SELECT value FROM json_each(?))")
            .bind(serde_json::to_string(messages)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows.into_iter().collect())
    }

    /// The titles of these tabs that do not follow what the program shows, each
    /// with the conversation the tab has now.
    pub async fn fixed_tab_titles(
        &self,
        tabs: &[&str],
    ) -> Result<HashMap<String, (String, Option<String>)>> {
        if tabs.is_empty() {
            return Ok(HashMap::new());
        }
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT id,title,json_extract(payloadJson,'$.agentTitleConversationId') FROM workspaceTabs WHERE id IN (SELECT value FROM json_each(?)) AND json_extract(payloadJson,'$.manualTitle')=1 AND trim(title)<>''")
            .bind(serde_json::to_string(tabs)?)
            .fetch_all(self.pool())
            .await?;
        Ok(rows
            .into_iter()
            .map(|(id, title, talk)| (id, (title, talk)))
            .collect())
    }
}

#[cfg(test)]
#[path = "work_title_store_tests.rs"]
mod tests;
