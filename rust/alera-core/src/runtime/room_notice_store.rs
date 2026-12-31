//! What a phone tells the user about the group chat. A step of an Agent looks
//! like an answer once it is stored, so what is worth a notice is written down
//! in the transaction that stores the message.
use super::{bot_assignment_models::BotAssignmentState, RuntimeStore};
use anyhow::Result;
use serde::Serialize;
use sqlx::{Row, SqliteConnection};

/// The number is never given out twice, so a phone can ask for what came later.
pub(super) const ROOM_NOTICE_TABLE: &str = "CREATE TABLE IF NOT EXISTS roomNotices (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    messageId TEXT NOT NULL UNIQUE REFERENCES roomMessages(id) ON DELETE CASCADE,
    kind TEXT NOT NULL
);";

const MAX_TEXT: i64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RoomNoticeKind {
    Done,
    Failed,
    Question,
    Reply,
}

impl RoomNoticeKind {
    /// None for what is progress, or was done by the user or the Bot.
    pub(super) fn of_event(state: BotAssignmentState) -> Option<Self> {
        use BotAssignmentState as State;
        match state {
            State::Reported => Some(Self::Done),
            State::Failed | State::Lost | State::Uncertain => Some(Self::Failed),
            State::NeedsInput => Some(Self::Question),
            State::Preparing | State::Running | State::Accepted | State::Stopped => None,
        }
    }

    fn column(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Question => "question",
            Self::Reply => "reply",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomNotice {
    pub sequence: i64,
    pub kind: String,
    pub message_id: String,
    /// The same for all notices of one work, so a later one replaces it.
    pub about: String,
    pub author_name: String,
    /// The name of the work, when it is about one.
    pub title: Option<String>,
    pub project_name: Option<String>,
    /// The beginning of the message.
    pub text: String,
    pub created_at: String,
    /// It was read somewhere, or nobody waits for the answer any more.
    pub settled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomNotices {
    pub latest: i64,
    /// The newest ones, oldest first.
    pub items: Vec<RoomNotice>,
    /// How many came before those.
    pub earlier: i64,
}

/// A card is told by its words, which are read before the text is cut.
fn beginning(text: String) -> String {
    let said = crate::chat_card::words(&text);
    said.chars().take(MAX_TEXT as usize).collect()
}

pub(super) async fn note(
    connection: &mut SqliteConnection,
    message: &str,
    kind: RoomNoticeKind,
) -> Result<()> {
    // The project of the message may be gone, and the message with it.
    sqlx::query("INSERT OR IGNORE INTO roomNotices(messageId,kind) SELECT id,?2 FROM roomMessages WHERE id=?1")
        .bind(message)
        .bind(kind.column())
        .execute(connection)
        .await?;
    Ok(())
}

impl RuntimeStore {
    pub async fn latest_room_notice(&self) -> Result<i64> {
        // Also counts one whose message was removed since.
        let latest: Option<i64> =
            sqlx::query_scalar("SELECT seq FROM sqlite_sequence WHERE name='roomNotices'")
                .fetch_optional(self.pool())
                .await?;
        Ok(latest.unwrap_or(0))
    }

    /// Without `after`, only where the list ends. The same for a number that
    /// was never given out, which comes from another database.
    pub async fn room_notices(&self, after: Option<i64>, limit: i64) -> Result<RoomNotices> {
        let latest = self.latest_room_notice().await?;
        let Some(after) = after.filter(|after| *after < latest) else {
            return Ok(RoomNotices {
                latest,
                items: Vec::new(),
                earlier: 0,
            });
        };
        let rows = sqlx::query("SELECT n.sequence,n.kind,n.messageId,COALESCE(m.assignmentId,m.id) AS about,m.authorName,COALESCE(a.title,w.title) AS title,COALESCE(p.name,w.hostName||' / '||w.projectName) AS projectName,CASE WHEN instr(m.text,'alera-card')>0 THEN m.text ELSE substr(m.text,1,?3) END AS text,m.createdAt,
                (m.sequence<=COALESCE((SELECT readSequence FROM roomState WHERE id=1),0)
                 OR m.sequence<=COALESCE(r.readSequence,0)
                 OR EXISTS(SELECT 1 FROM roomQuestions q WHERE q.messageId=m.id AND q.closedAt IS NOT NULL)
                 OR (m.event='needsInput' AND COALESCE(a.state,(SELECT json_extract(e.event,'$.state') FROM remoteReports e WHERE e.target=w.target AND e.command=w.command ORDER BY e.seq DESC LIMIT 1),'')<>'needsInput')) AS settled
            FROM roomNotices n JOIN roomMessages m ON m.id=n.messageId
            LEFT JOIN rooms r ON r.projectId=m.projectId
            LEFT JOIN projects p ON p.id=m.projectId
            LEFT JOIN botAssignments a ON a.id=m.assignmentId
            LEFT JOIN roomRemoteWork w ON w.command=m.assignmentId
            WHERE n.sequence>?1 AND n.sequence<=?4 ORDER BY n.sequence DESC LIMIT ?2")
            .bind(after)
            .bind(limit)
            .bind(MAX_TEXT)
            .bind(latest)
            .fetch_all(self.pool())
            .await?;
        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM roomNotices WHERE sequence>? AND sequence<=?")
                .bind(after)
                .bind(latest)
                .fetch_one(self.pool())
                .await?;
        let mut items = rows
            .iter()
            .map(|row| {
                Ok(RoomNotice {
                    sequence: row.try_get("sequence")?,
                    kind: row.try_get("kind")?,
                    message_id: row.try_get("messageId")?,
                    about: row.try_get("about")?,
                    author_name: row.try_get("authorName")?,
                    title: row.try_get("title")?,
                    project_name: row.try_get("projectName")?,
                    text: beginning(row.try_get("text")?),
                    created_at: row.try_get("createdAt")?,
                    settled: row.try_get("settled")?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        items.reverse();
        let earlier = (total - items.len() as i64).max(0);
        Ok(RoomNotices {
            latest,
            items,
            earlier,
        })
    }
}

#[cfg(test)]
#[path = "room_notice_store_tests.rs"]
mod room_notice_store_tests;
