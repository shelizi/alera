//! What each piece of work used, kept for good, also after the work itself was
//! removed. One row is one turn: from its beginning to its report. It names the
//! work only by its ID and never holds a title, a task or an account email.
use super::{
    bot_assignment_models::{BotAssignment, BotAssignmentState as State},
    bot_followed_store::FOLLOWED_AGENT,
    RuntimeStore,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::{sqlite::SqliteRow, Row, SqliteConnection};

pub(super) const WORK_USAGE_SCHEMA: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS workUsage (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        assignmentId TEXT NOT NULL,
        agent TEXT NOT NULL,
        startedAt INTEGER NOT NULL,
        endedAt INTEGER,
        measuredAt INTEGER,
        accountKey TEXT,
        model TEXT,
        effort TEXT,
        inputTokens INTEGER,
        cachedInputTokens INTEGER,
        cacheCreationTokens INTEGER,
        outputTokens INTEGER,
        weekPercent REAL,
        sessionPercent REAL,
        shared INTEGER NOT NULL DEFAULT 0,
        algorithmVersion INTEGER NOT NULL DEFAULT 0,
        workType TEXT,
        estimatedWeekPercent REAL,
        estimatedP80WeekPercent REAL
    );",
    "CREATE INDEX IF NOT EXISTS workUsageAssignmentIdx ON workUsage(assignmentId);",
    "CREATE INDEX IF NOT EXISTS workUsagePendingIdx ON workUsage(endedAt) WHERE measuredAt IS NULL;",
];

/// A turn that ended and was not measured yet. Times are milliseconds since
/// the epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedWork {
    pub id: i64,
    pub assignment_id: String,
    pub agent: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub workspace_id: Option<String>,
    /// The ID the Agent gave its conversation.
    pub native_id: Option<String>,
    pub dispatched_effort: Option<String>,
    pub work_type: Option<String>,
    pub estimated_week_percent: Option<f64>,
    pub estimated_p80_week_percent: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkTokens {
    pub input: i64,
    pub cached_input: i64,
    pub cache_creation: i64,
    pub output: i64,
}

/// What could be read. Everything that is missing is no data and not zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkUse {
    pub algorithm_version: i64,
    pub account_key: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub tokens: Option<WorkTokens>,
    /// The part of the weekly and the five-hour quota, in percent.
    pub week_percent: Option<f64>,
    pub session_percent: Option<f64>,
    /// Others used the account too, so the parts were split by tokens.
    pub shared: bool,
}

/// Prefix marking `workUsage` rows that belong to the lead Bot itself rather
/// than a dispatched worker assignment.
pub const LEAD_USAGE_PREFIX: &str = "lead:";

/// Conservative Host-side classifier used only for `workUsage` cost buckets
/// (never for `restrictDispatch` allowlist checks). Explicit `workType` always
/// wins; ambiguous tasks return `None` and fall back to model-level stats.
pub fn infer_usage_work_type(
    explicit: Option<&str>,
    title: Option<&str>,
    task: &str,
) -> Option<String> {
    if let Some(raw) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(raw.to_ascii_lowercase());
    }
    let text = match title.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => format!("{t} {task}").to_ascii_lowercase(),
        None => task.to_ascii_lowercase(),
    };
    let has = |terms: &[&str]| terms.iter().any(|term| text.contains(term));
    if has(&[
        "cargo test",
        "cargo build",
        "flutter test",
        "make test",
        "full test",
        "compile",
        "編譯",
        "完整測試",
        "跑測試",
        "run tests",
    ]) {
        Some("buildTest".to_string())
    } else if has(&[
        "review",
        "audit",
        "inventory",
        "inspect",
        "investigate",
        "盤點",
        "審查",
        "檢視",
        "調查",
    ]) {
        Some("review".to_string())
    } else if has(&["refactor", "cleanup", "重構", "拆分", "清理"]) {
        Some("refactor".to_string())
    } else if has(&["docs", "readme", "documentation", "文件", "說明"]) {
        Some("docs".to_string())
    } else if has(&["fix", "bug", "hotfix", "crash", "regression", "修", "錯誤"]) {
        Some("fix".to_string())
    } else if has(&[
        "feat",
        "implement",
        "add ",
        "create ",
        "新增",
        "實作",
        "加入",
    ]) {
        Some("feature".to_string())
    } else {
        None
    }
}

impl WorkUse {
    pub const CURRENT_ALGORITHM_VERSION: i64 = 1;
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredWork {
    pub assignment_id: String,
    pub agent: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub work_type: Option<String>,
    pub estimated_week_percent: Option<f64>,
    pub estimated_p80_week_percent: Option<f64>,
    pub used: WorkUse,
}

/// Work whose Agent runs elsewhere cannot be measured here, and an Agent that
/// is only followed was given no work.
fn is_measured(item: &BotAssignment) -> bool {
    item.worker_bot_id.is_none()
        && item.chain.host_id.is_none()
        && item.profile_id != FOLLOWED_AGENT
}

pub(super) async fn begin_turn(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    at: DateTime<Utc>,
) -> Result<()> {
    if is_measured(item) {
        sqlx::query("INSERT INTO workUsage(assignmentId,agent,startedAt,effort,workType) SELECT ?1,?2,?3,(SELECT json_extract(payloadJson,'$.dispatchEffort') FROM workspaceTabs WHERE id=?4 AND json_valid(payloadJson)),(SELECT workType FROM botAssignments WHERE id=?1) WHERE NOT EXISTS(SELECT 1 FROM workUsage WHERE assignmentId=?1 AND endedAt IS NULL)")
            .bind(&item.id)
            .bind(&item.agent_type)
            .bind(at.timestamp_millis())
            .bind(&item.tab_id)
            .execute(connection)
            .await?;
    }
    Ok(())
}

/// Call in the transaction that changes the state of the work.
pub(super) async fn follow_turn(
    connection: &mut SqliteConnection,
    item: &BotAssignment,
    before: State,
    now: DateTime<Utc>,
) -> Result<()> {
    // It runs on another company's computers, so nothing here can be measured.
    if item.is_external() {
        return Ok(());
    }
    match item.state {
        State::Running => {
            let first = before == State::Preparing;
            let at = if first { item.created_at } else { now };
            begin_turn(connection, item, at).await?;
        }
        State::Reported | State::Accepted | State::Failed | State::Stopped => {
            sqlx::query("UPDATE workUsage SET endedAt=? WHERE assignmentId=? AND endedAt IS NULL")
                .bind(now.timestamp_millis())
                .bind(&item.id)
                .execute(connection)
                .await?;
        }
        // Nobody saw when it ended, so there is nothing to measure.
        State::Lost => {
            sqlx::query("UPDATE workUsage SET endedAt=?1,measuredAt=?1 WHERE assignmentId=?2 AND endedAt IS NULL")
                .bind(now.timestamp_millis())
                .bind(&item.id)
                .execute(connection)
                .await?;
        }
        State::Preparing | State::NeedsInput | State::Uncertain => {}
    }
    Ok(())
}

fn measured(row: &SqliteRow) -> Result<MeasuredWork> {
    let input: Option<i64> = row.try_get("inputTokens")?;
    let count = |name: &str| -> Result<i64> {
        Ok(row.try_get::<Option<i64>, _>(name)?.unwrap_or_default())
    };
    Ok(MeasuredWork {
        assignment_id: row.try_get("assignmentId")?,
        agent: row.try_get("agent")?,
        started_at: row.try_get("startedAt")?,
        ended_at: row.try_get("endedAt")?,
        work_type: row.try_get("workType")?,
        estimated_week_percent: row.try_get("estimatedWeekPercent")?,
        estimated_p80_week_percent: row.try_get("estimatedP80WeekPercent")?,
        used: WorkUse {
            algorithm_version: row.try_get("algorithmVersion")?,
            account_key: row.try_get("accountKey")?,
            model: row.try_get("model")?,
            effort: row.try_get("effort")?,
            tokens: match input {
                Some(input) => Some(WorkTokens {
                    input,
                    cached_input: count("cachedInputTokens")?,
                    cache_creation: count("cacheCreationTokens")?,
                    output: count("outputTokens")?,
                }),
                None => None,
            },
            week_percent: row.try_get("weekPercent")?,
            session_percent: row.try_get("sessionPercent")?,
            shared: row.try_get("shared")?,
        },
    })
}

impl RuntimeStore {
    /// Oldest first.
    pub async fn ended_work_to_measure(&self) -> Result<Vec<EndedWork>> {
        let rows = sqlx::query("SELECT u.id,u.assignmentId,u.agent,u.startedAt,u.endedAt,a.workspaceId,c.nativeId,u.effort,COALESCE(u.workType,a.workType) AS workType,u.estimatedWeekPercent,u.estimatedP80WeekPercent FROM workUsage u LEFT JOIN botAssignments a ON a.id=u.assignmentId LEFT JOIN assignmentConversations c ON c.assignmentId=u.assignmentId WHERE u.endedAt IS NOT NULL AND u.measuredAt IS NULL ORDER BY u.endedAt,u.id")
            .fetch_all(self.pool())
            .await?;
        rows.iter()
            .map(|row| {
                Ok(EndedWork {
                    id: row.try_get("id")?,
                    assignment_id: row.try_get("assignmentId")?,
                    agent: row.try_get("agent")?,
                    started_at: row.try_get("startedAt")?,
                    ended_at: row.try_get("endedAt")?,
                    workspace_id: row.try_get("workspaceId")?,
                    native_id: row.try_get("nativeId")?,
                    dispatched_effort: row.try_get("effort")?,
                    work_type: row.try_get("workType")?,
                    estimated_week_percent: row.try_get("estimatedWeekPercent")?,
                    estimated_p80_week_percent: row.try_get("estimatedP80WeekPercent")?,
                })
            })
            .collect()
    }

    /// Records the dispatch-time estimate and Host-inferred usage category on
    /// the open `workUsage` turn without altering `botAssignments.workType`.
    pub async fn save_work_estimate(
        &self,
        assignment_id: &str,
        estimated_week_percent: Option<f64>,
        estimated_p80_week_percent: Option<f64>,
        inferred_work_type: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE workUsage SET estimatedWeekPercent=COALESCE(?,estimatedWeekPercent),estimatedP80WeekPercent=COALESCE(?,estimatedP80WeekPercent),workType=COALESCE(workType,?) WHERE assignmentId=? AND measuredAt IS NULL",
        )
        .bind(estimated_week_percent)
        .bind(estimated_p80_week_percent)
        .bind(inferred_work_type)
        .bind(assignment_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Without anything read, the row says that there is no data.
    pub async fn save_work_use(&self, id: i64, used: &WorkUse, now: DateTime<Utc>) -> Result<()> {
        let tokens = used.tokens;
        sqlx::query("UPDATE workUsage SET measuredAt=?,accountKey=?,model=?,effort=?,inputTokens=?,cachedInputTokens=?,cacheCreationTokens=?,outputTokens=?,weekPercent=?,sessionPercent=?,shared=?,algorithmVersion=? WHERE id=? AND measuredAt IS NULL")
            .bind(now.timestamp_millis())
            .bind(&used.account_key)
            .bind(&used.model)
            .bind(&used.effort)
            .bind(tokens.map(|tokens| tokens.input))
            .bind(tokens.map(|tokens| tokens.cached_input))
            .bind(tokens.map(|tokens| tokens.cache_creation))
            .bind(tokens.map(|tokens| tokens.output))
            .bind(used.week_percent)
            .bind(used.session_percent)
            .bind(used.shared)
            .bind(used.algorithm_version)
            .bind(id)
            .execute(self.pool())
            .await?;
        Ok(())
    }

    /// Turns with a figure, oldest first.
    pub async fn measured_work_since(&self, since: i64) -> Result<Vec<MeasuredWork>> {
        sqlx::query("SELECT * FROM workUsage WHERE measuredAt IS NOT NULL AND inputTokens IS NOT NULL AND endedAt>=? ORDER BY endedAt,id")
            .bind(since)
            .fetch_all(self.pool())
            .await?
            .iter()
            .map(measured)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::bot_assignment_store_tests::{id, start, store};
    use super::super::{BotAssignmentEvent as Event, NewBotAssignment};
    use super::*;
    use chrono::Duration;

    fn at(minutes: i64) -> DateTime<Utc> {
        start() + Duration::minutes(minutes)
    }

    async fn work(store: &RuntimeStore) -> String {
        let work = NewBotAssignment {
            id: id(1001),
            bot_id: id(1),
            chat_id: id(11),
            title: Some("Private title".into()),
            task: "Private task".into(),
            project_id: "project".into(),
            workspace_id: "workspace".into(),
            workspace_instance_id: "instance".into(),
            workspace_name: "Workspace".into(),
            profile_id: "profile".into(),
            profile_name: "Codex".into(),
            agent_type: "codex".into(),
        };
        store.create_bot_assignment(work, at(0)).await.unwrap().id
    }

    #[tokio::test]
    async fn each_turn_is_measured_once_and_stays_without_its_work() {
        let (_dir, store) = store().await;
        let work = work(&store).await;
        let started = Event::Started {
            tab_id: "tab".into(),
            session_id: "session".into(),
            session_instance: 7,
        };
        for (event, minute) in [
            (started, 2),
            (Event::NeedsInput, 3),
            (Event::Resumed, 4),
            (Event::Reported { report: None }, 10),
            (Event::Resumed, 20),
        ] {
            let result = store.advance_bot_assignment(&work, event, at(minute));
            result.await.unwrap();
        }
        store
            .keep_native_conversation(&work, "native")
            .await
            .unwrap();
        // The second turn still runs. The first began when it was given.
        let ended = store.ended_work_to_measure().await.unwrap();
        assert_eq!(ended.len(), 1);
        assert_eq!(ended[0].started_at, at(0).timestamp_millis());
        assert_eq!(ended[0].ended_at, at(10).timestamp_millis());
        assert_eq!(ended[0].native_id.as_deref(), Some("native"));

        let used = WorkUse {
            algorithm_version: WorkUse::CURRENT_ALGORITHM_VERSION,
            account_key: Some("default".into()),
            model: Some("gpt-6".into()),
            effort: Some("high".into()),
            tokens: Some(WorkTokens {
                input: 5,
                cached_input: 6,
                cache_creation: 0,
                output: 7,
            }),
            week_percent: Some(1.5),
            session_percent: None,
            shared: true,
        };
        store
            .save_work_use(ended[0].id, &used, at(11))
            .await
            .unwrap();
        assert!(store.ended_work_to_measure().await.unwrap().is_empty());

        let result = store.advance_bot_assignment(&work, Event::Stopped, at(30));
        result.await.unwrap();
        let second = store.ended_work_to_measure().await.unwrap();
        assert_eq!(second[0].started_at, at(20).timestamp_millis());
        store
            .save_work_use(second[0].id, &WorkUse::default(), at(31))
            .await
            .unwrap();

        sqlx::query("DELETE FROM botAssignments")
            .execute(store.pool())
            .await
            .unwrap();
        // The turn without data is not listed as if it had used nothing.
        let measured = store.measured_work_since(0).await.unwrap();
        assert_eq!(measured.len(), 1);
        assert_eq!(measured[0].used, used);
        assert!(store
            .measured_work_since(at(11).timestamp_millis())
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn lost_work_is_not_measured() {
        let (_dir, store) = store().await;
        let work = work(&store).await;
        let started = Event::Started {
            tab_id: "tab".into(),
            session_id: "session".into(),
            session_instance: 7,
        };
        let lost = Event::Lost {
            error: "gone".into(),
        };
        for event in [started, lost] {
            let result = store.advance_bot_assignment(&work, event, at(5));
            result.await.unwrap();
        }
        assert!(store.ended_work_to_measure().await.unwrap().is_empty());
        assert!(store.measured_work_since(0).await.unwrap().is_empty());
    }

    #[test]
    fn infers_usage_work_type_without_overriding_explicit_values() {
        assert_eq!(
            infer_usage_work_type(Some("BugFix"), Some("Review"), "cargo test").as_deref(),
            Some("bugfix")
        );
        assert_eq!(
            infer_usage_work_type(None, Some("1.38 編譯和完整測試"), "").as_deref(),
            Some("buildTest")
        );
        assert_eq!(
            infer_usage_work_type(None, Some("盤點審查"), "check quota files").as_deref(),
            Some("review")
        );
        assert_eq!(
            infer_usage_work_type(None, Some("General update"), "adjust spacing"),
            None
        );
    }
}
