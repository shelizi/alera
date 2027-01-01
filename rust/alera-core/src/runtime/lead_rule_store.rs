//! Standing rules the user gave the lead. The Host keeps them and writes the
//! active ones into the lead's instruction file, so that neither a new
//! conversation nor a compacted one depends on the Agent remembering them.
use super::{
    room_store::{message, RoomAuthor, RoomMessage},
    store::{format_timestamp, parse_timestamp},
    RuntimeStore,
};
use anyhow::{bail, ensure, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::Row;
use uuid::Uuid;

pub const MAX_LEAD_RULE_CHARS: usize = 300;
pub const MAX_LEAD_RULE_TOPIC_CHARS: usize = 60;
/// Of all active rules together. They are part of every turn's instructions.
pub const MAX_LEAD_RULES_CHARS: usize = 6000;

pub const LEAD_RULES_FULL: &str = "lead_rules_full";
pub const LEAD_RULE_SOURCE_UNKNOWN: &str = "lead_rule_source_unknown";

pub(super) const LEAD_RULE_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS leadRules (
        id TEXT PRIMARY KEY,
        botId TEXT NOT NULL,
        topic TEXT NOT NULL,
        topicKey TEXT NOT NULL,
        text TEXT NOT NULL,
        sourceMessageId TEXT NOT NULL,
        createdAt TEXT NOT NULL,
        status TEXT NOT NULL CHECK(status IN ('active','replaced','retired')),
        replacedBy TEXT
    );",
    "CREATE UNIQUE INDEX IF NOT EXISTS leadRuleTopicIdx ON leadRules(botId,topicKey) WHERE status='active';",
    "CREATE INDEX IF NOT EXISTS leadRuleBotIdx ON leadRules(botId,status,createdAt);",
    "CREATE INDEX IF NOT EXISTS roomMessageAuthorIdx ON roomMessages(author,sequence);",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeadRule {
    pub id: String,
    pub topic: String,
    pub text: String,
    /// The message of the user the rule comes from.
    pub source_message_id: String,
    pub created_at: DateTime<Utc>,
    pub active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewLeadRule {
    pub topic: String,
    pub text: String,
    pub source_message_id: String,
    /// Rules about the same matter under another topic.
    pub replaces: Vec<String>,
}

/// An open question to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenRoomQuestion {
    pub message_id: String,
    pub text: String,
    /// It asks to agree to something.
    pub approval: bool,
}

fn one_line(value: &str, limit: usize, what: &str) -> Result<String> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure!(!value.is_empty(), "A rule needs a {what}");
    ensure!(
        value.chars().count() <= limit,
        "The {what} is longer than {limit} characters"
    );
    Ok(value)
}

impl RuntimeStore {
    pub async fn lead_rules(&self, bot_id: &str, with_inactive: bool) -> Result<Vec<LeadRule>> {
        let rows = sqlx::query(
            "SELECT * FROM leadRules WHERE botId=?1 AND (?2 OR status='active') ORDER BY createdAt,id LIMIT 500",
        )
        .bind(bot_id)
        .bind(with_inactive)
        .fetch_all(self.pool())
        .await?;
        rows.iter()
            .map(|row| {
                Ok(LeadRule {
                    id: row.try_get("id")?,
                    topic: row.try_get("topic")?,
                    text: row.try_get("text")?,
                    source_message_id: row.try_get("sourceMessageId")?,
                    created_at: parse_timestamp(&row.try_get::<String, _>("createdAt")?),
                    active: row.try_get::<String, _>("status")? == "active",
                })
            })
            .collect()
    }

    /// A rule about a matter that has one already takes its place, so two
    /// answers to one question never stand side by side.
    pub async fn add_lead_rule(
        &self,
        bot_id: &str,
        rule: NewLeadRule,
        now: DateTime<Utc>,
    ) -> Result<(String, Vec<String>)> {
        let topic = one_line(&rule.topic, MAX_LEAD_RULE_TOPIC_CHARS, "topic")?;
        let text = one_line(&rule.text, MAX_LEAD_RULE_CHARS, "text")?;
        let key = topic.to_lowercase();
        let source = self.room_message(&rule.source_message_id).await?;
        // Only what the user wrote can become a lasting rule.
        if !source.is_some_and(|source| source.author == RoomAuthor::User) {
            bail!(LEAD_RULE_SOURCE_UNKNOWN);
        }
        let id = Uuid::new_v4().to_string();
        let mut tx = self.begin_write().await?;
        let active: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,topicKey,length(topic)+length(text) FROM leadRules WHERE botId=? AND status='active'",
        )
        .bind(bot_id)
        .fetch_all(&mut *tx)
        .await?;
        for wanted in &rule.replaces {
            ensure!(
                active.iter().any(|(id, ..)| id == wanted),
                "No active rule has the id {wanted}"
            );
        }
        let (replaced, kept): (Vec<_>, Vec<_>) = active
            .into_iter()
            .partition(|(id, topic, _)| *topic == key || rule.replaces.contains(id));
        let used: i64 = kept.iter().map(|(.., length)| length).sum();
        let added = topic.chars().count() + text.chars().count();
        if used as usize + added > MAX_LEAD_RULES_CHARS {
            bail!(LEAD_RULES_FULL);
        }
        for (old, ..) in &replaced {
            sqlx::query("UPDATE leadRules SET status='replaced',replacedBy=? WHERE id=?")
                .bind(&id)
                .bind(old)
                .execute(&mut *tx)
                .await?;
        }
        sqlx::query("INSERT INTO leadRules(id,botId,topic,topicKey,text,sourceMessageId,createdAt,status) VALUES(?,?,?,?,?,?,?,'active')")
            .bind(&id)
            .bind(bot_id)
            .bind(&topic)
            .bind(&key)
            .bind(&text)
            .bind(&rule.source_message_id)
            .bind(format_timestamp(now))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok((id, replaced.into_iter().map(|(id, ..)| id).collect()))
    }

    pub async fn retire_lead_rule(&self, bot_id: &str, id: &str) -> Result<bool> {
        let changed = sqlx::query(
            "UPDATE leadRules SET status='retired' WHERE botId=? AND id=? AND status='active'",
        )
        .bind(bot_id)
        .bind(id)
        .execute(self.pool())
        .await?;
        Ok(changed.rows_affected() == 1)
    }

    /// The newest first.
    pub async fn recent_user_room_messages(&self, limit: i64) -> Result<Vec<RoomMessage>> {
        sqlx::query("SELECT * FROM roomMessages WHERE author='user' ORDER BY sequence DESC LIMIT ?")
            .bind(limit)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(message)
            .collect()
    }

    /// The newest first.
    pub async fn unanswered_room_questions(&self, limit: i64) -> Result<Vec<OpenRoomQuestion>> {
        let rows: Vec<(String, String, bool)> = sqlx::query_as(
            "SELECT q.messageId,m.text,q.confirm IS NOT NULL FROM roomQuestions q JOIN roomMessages m ON m.id=q.messageId
             WHERE q.answers IS NULL AND q.closedAt IS NULL AND q.ended IS NULL AND q.answeredBy IS NULL
             ORDER BY m.sequence DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(self.pool())
        .await?;
        Ok(rows
            .into_iter()
            .map(|(message_id, text, approval)| OpenRoomQuestion {
                message_id,
                text,
                approval,
            })
            .collect())
    }
}

#[cfg(test)]
#[path = "lead_rule_store_tests.rs"]
mod tests;
