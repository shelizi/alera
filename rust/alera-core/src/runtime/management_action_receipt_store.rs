//! Write-ahead receipt ledger for explicitly approved named Management Agent
//! actions. This is evidence, never a queue of work to replay after restart.
use super::RuntimeStore;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use sqlx::Row;

const MAX_RECEIPTS: i64 = 128;
const MAX_RECEIPT_BYTES: usize = 32 * 1024;
fn uuid(value: &str) -> bool {
    uuid::Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}
fn identity<'a>(
    session: &str,
    generation: &str,
    receipt: &'a Value,
) -> Result<(&'a str, &'a str, &'a str, String)> {
    let id = receipt["actionId"]
        .as_str()
        .filter(|s| uuid(s))
        .context("Invalid action identity")?;
    let turn = receipt["turnId"]
        .as_str()
        .filter(|s| uuid(s))
        .context("Invalid action turn")?;
    let status = receipt["status"]
        .as_str()
        .context("Missing action status")?;
    if !uuid(session) || !uuid(generation) || !receipt["action"].is_object() {
        bail!("Invalid management receipt scope");
    }
    let raw = serde_json::to_string(receipt)?;
    if raw.len() > MAX_RECEIPT_BYTES {
        bail!("Management action receipt exceeds storage limit");
    }
    Ok((id, turn, status, raw))
}
fn terminal(status: &str) -> bool {
    matches!(status, "applied" | "failed" | "uncertain" | "delivered")
}
fn transition(previous: &str, next: &str) -> bool {
    match previous {
        "applying" => matches!(next, "applied" | "failed" | "uncertain" | "queued"),
        "queued" => matches!(next, "delivered" | "uncertain"),
        _ => false,
    }
}
fn summary(
    receipt: &Value,
    generation: &str,
    updated: &str,
    live_generation: Option<&str>,
) -> Value {
    let previous = receipt["status"].as_str().unwrap_or("uncertain");
    let timed_out = previous == "queued"
        && chrono::DateTime::parse_from_rfc3339(updated).is_ok_and(|at| {
            chrono::Utc::now().signed_duration_since(at.with_timezone(&chrono::Utc))
                >= chrono::Duration::seconds(60)
        });
    let interrupted = timed_out
        || (matches!(previous, "applying" | "queued") && live_generation != Some(generation));
    let status = if interrupted { "uncertain" } else { previous };
    let note = if timed_out {
        Some("PTY delivery acknowledgment timed out. Inspect the target before retrying; no automatic replay.".to_owned())
    } else if interrupted {
        Some("Host or management generation changed before a final receipt. Inspect the target; never automatically replay.".to_owned())
    } else {
        receipt["result"]["message"]
            .as_str()
            .or_else(|| receipt["result"]["note"].as_str())
            .map(|s| s.chars().take(400).collect())
    };
    // Historical summaries intentionally omit full text, paths, native
    // provider IDs and reviewed setting values, even for mobile Review.
    let observation = &receipt["taskObservation"];
    let task_status = observation["status"].as_str().or_else(|| {
        (previous == "delivered" && receipt["action"]["kind"] == "agentMessage")
            .then_some("notObserved")
    });
    json!({"actionId":receipt["actionId"],"turnId":receipt["turnId"],"generation":generation,
        "actionKind":receipt["action"]["kind"],"status":status,"previousStatus":previous,
        "updatedAt":updated,"note":note,"agentCompleted":false,"verifyBeforeRetry":interrupted||status=="uncertain",
        "taskStatus":task_status,"taskStartedAt":observation["startedAt"],"taskEndedAt":observation["endedAt"],
        "reportAvailable":observation["reportExcerpt"].is_string(),"taskSuccessVerified":false})
}
impl RuntimeStore {
    /// Must commit before a named management action produces any side effect.
    /// An existing claim is a conflict, including an identical replay.
    pub async fn claim_management_action_receipt(
        &self,
        session: &str,
        generation: &str,
        receipt: &Value,
    ) -> Result<()> {
        let (id, turn, status, raw) = identity(session, generation, receipt)?;
        if status != "applying" {
            bail!("Only a claimed approval can be recorded");
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let current: Option<String> = sqlx::query_scalar(
            "SELECT lastGeneration FROM managementSessions WHERE id=? AND archived=0",
        )
        .bind(session)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        if current.as_deref() != Some(generation) {
            bail!("Management receipt generation changed");
        }
        let exists: Option<String> =
            sqlx::query_scalar("SELECT actionId FROM managementActionReceipts WHERE actionId=?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        if exists.is_some() {
            bail!("Management action already durably claimed");
        }
        let count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM managementActionReceipts WHERE sessionId=?")
                .bind(session)
                .fetch_one(&mut *tx)
                .await?;
        if count >= MAX_RECEIPTS {
            // Keep in-flight receipts from this generation. Old unresolved
            // rows are historical evidence and may be pruned only at the cap.
            let removed=sqlx::query("DELETE FROM managementActionReceipts WHERE actionId IN (SELECT actionId FROM managementActionReceipts WHERE sessionId=? AND (generation<>? OR status IN ('applied','failed','uncertain','delivered')) ORDER BY updatedAt,actionId LIMIT ?)")
                .bind(session).bind(generation).bind(count-MAX_RECEIPTS+1).execute(&mut *tx).await?;
            if removed.rows_affected() < (count - MAX_RECEIPTS + 1) as u64 {
                bail!("Management receipt capacity exhausted");
            }
        }
        sqlx::query("INSERT INTO managementActionReceipts(actionId,sessionId,generation,turnId,status,receiptJson,createdAt,updatedAt) VALUES(?,?,?,?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
            .bind(id).bind(session).bind(generation).bind(turn).bind(status).bind(raw).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Only state transitions on an existing immutable approval are accepted.
    /// The old generation can settle its own late writer acknowledgment,
    /// but cannot claim a new action in a replaced management conversation.
    pub async fn settle_management_action_receipt(
        &self,
        session: &str,
        generation: &str,
        receipt: &Value,
    ) -> Result<()> {
        let (id, turn, status, raw) = identity(session, generation, receipt)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let row=sqlx::query("SELECT status,receiptJson,turnId FROM managementActionReceipts WHERE actionId=? AND sessionId=? AND generation=?")
            .bind(id).bind(session).bind(generation).fetch_optional(&mut *tx).await?.context("No durable management claim")?;
        let previous: String = row.try_get("status")?;
        let previous_raw: String = row.try_get("receiptJson")?;
        let previous_turn: String = row.try_get("turnId")?;
        let old: Value = serde_json::from_str(&previous_raw)?;
        if previous_turn != turn || old["action"] != receipt["action"] {
            bail!("Management receipt payload changed");
        }
        if previous == status && old == *receipt && (terminal(status) || status == "queued") {
            tx.commit().await?;
            return Ok(());
        }
        // The actual writer may acknowledge after a temporary database
        // failure prevented the intermediate queued receipt from persisting.
        // Preserve that exact evidence without synthesizing task completion.
        let recovered_writer_ack = previous == "applying"
            && status == "delivered"
            && matches!(old["action"]["kind"].as_str(), Some("agentMessage" | "terminalInput"))
            && receipt["result"]["ptyWriteCompleted"] == true
            && receipt["result"]["agentCompleted"] == false;
        if !transition(&previous, status) && !recovered_writer_ack {
            bail!("Invalid management receipt transition");
        }
        sqlx::query("UPDATE managementActionReceipts SET status=?,receiptJson=?,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE actionId=? AND sessionId=? AND generation=?")
            .bind(status).bind(raw).bind(id).bind(session).bind(generation).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn management_action_receipt(
        &self,
        generation: &str,
        action_id: &str,
    ) -> Result<Option<(String, Value)>> {
        if !uuid(generation) || !uuid(action_id) {
            bail!("Invalid receipt identity");
        }
        let row=sqlx::query("SELECT sessionId,receiptJson FROM managementActionReceipts WHERE actionId=? AND generation=?")
            .bind(action_id).bind(generation).fetch_optional(self.pool()).await?;
        row.map(|row| {
            Ok((
                row.try_get("sessionId")?,
                serde_json::from_str::<Value>(&row.try_get::<String, _>("receiptJson")?)?,
            ))
        })
        .transpose()
    }
    /// Persist provider turn evidence separately from the delivery result.
    pub async fn observe_management_action_turn(
        &self,
        generation: &str,
        action_id: &str,
        evidence: &Value,
    ) -> Result<()> {
        if !uuid(generation)
            || !uuid(action_id)
            || evidence["provider"] != "codex"
            || evidence["promptMatched"] != true
            || evidence["taskSuccessVerified"] != false
            || !evidence["nativeSessionId"].as_str().is_some_and(uuid)
            || !evidence["nativeTurnId"].as_str().is_some_and(uuid)
        {
            bail!("Invalid native turn evidence");
        }
        let status = evidence["status"]
            .as_str()
            .context("Missing observation status")?;
        let started = evidence["startedAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .context("Invalid observation start")?;
        let ended = evidence["endedAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok());
        if !matches!(status, "startObserved" | "turnEnded" | "interrupted")
            || (status == "startObserved"
                && (!evidence["endedAt"].is_null() || !evidence["reportExcerpt"].is_null()))
            || (status != "startObserved" && ended.is_none_or(|at| at < started))
            || (!evidence["reportExcerpt"].is_null()
                && !evidence["reportExcerpt"]
                    .as_str()
                    .is_some_and(|s| s.len() <= 4096))
            || evidence.as_object().is_none_or(|o| {
                o.keys().any(|k| {
                    !matches!(
                        k.as_str(),
                        "provider"
                            | "sessionId"
                            | "sessionInstanceId"
                            | "workspaceId"
                            | "tabId"
                            | "conversationId"
                            | "nativeSessionId"
                            | "nativeTurnId"
                            | "promptMatched"
                            | "startedAt"
                            | "endedAt"
                            | "status"
                            | "reportExcerpt"
                            | "reportTruncated"
                            | "taskSuccessVerified"
                    )
                })
            })
        {
            bail!("Invalid task observation payload");
        }
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let raw:String=sqlx::query_scalar("SELECT receiptJson FROM managementActionReceipts WHERE actionId=? AND generation=? AND status='delivered'")
            .bind(action_id).bind(generation).fetch_optional(&mut *tx).await?.context("No delivered management action")?;
        let mut receipt: Value = serde_json::from_str(&raw)?;
        let target = &receipt["action"]["target"];
        if receipt["action"]["kind"] != "agentMessage"
            || target["provider"] != "codex"
            || target["workspace"]["workspaceId"] != evidence["workspaceId"]
            || ["sessionId", "sessionInstanceId", "tabId", "conversationId"]
                .iter()
                .any(|key| target[*key] != evidence[*key] || target[*key].is_null())
        {
            bail!("Observation target does not match reviewed action");
        }
        let old = &receipt["taskObservation"];
        if old == evidence {
            tx.commit().await?;
            return Ok(());
        }
        if !old.is_null()
            && (old["status"] != "startObserved"
                || status == "startObserved"
                || ["nativeSessionId", "nativeTurnId", "startedAt"]
                    .iter()
                    .any(|key| old[*key] != evidence[*key]))
        {
            bail!("Native turn observation changed or is already final");
        }
        receipt["taskObservation"] = evidence.clone();
        let raw = serde_json::to_string(&receipt)?;
        if raw.len() > MAX_RECEIPT_BYTES {
            bail!("Task observation exceeds receipt limit");
        }
        sqlx::query("UPDATE managementActionReceipts SET receiptJson=?,updatedAt=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE actionId=? AND generation=? AND status='delivered'")
            .bind(raw).bind(action_id).bind(generation).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn recent_management_action_receipts(
        &self,
        session: &str,
        live_generation: Option<&str>,
    ) -> Result<Vec<Value>> {
        if !uuid(session) || live_generation.is_some_and(|g| !uuid(g)) {
            bail!("Invalid management receipt scope");
        }
        let rows=sqlx::query("SELECT generation,receiptJson,updatedAt FROM managementActionReceipts WHERE sessionId=? ORDER BY updatedAt DESC,actionId DESC LIMIT 16")
            .bind(session).fetch_all(self.pool()).await?;
        rows.into_iter()
            .map(|r| {
                let generation: String = r.try_get("generation")?;
                let raw: String = r.try_get("receiptJson")?;
                let updated: String = r.try_get("updatedAt")?;
                Ok(summary(
                    &serde_json::from_str(&raw)?,
                    &generation,
                    &updated,
                    live_generation,
                ))
            })
            .collect()
    }
}

impl RuntimeStore {
    /// Compact global feed; no instructions, reports or native IDs.
    pub async fn management_attention_results(&self) -> Result<Vec<Value>> {
        let rows=sqlx::query("SELECT r.sessionId,r.actionId,r.status,r.updatedAt,json_extract(r.receiptJson,'$.taskObservation.status') AS taskStatus FROM managementActionReceipts r JOIN managementSessions s ON s.id=r.sessionId WHERE s.archived=0 AND r.status IN ('applied','failed','uncertain','delivered') ORDER BY r.updatedAt DESC,r.actionId DESC LIMIT 32")
            .fetch_all(self.pool()).await?;
        rows.into_iter()
            .map(|r| {
                let session: String = r.try_get("sessionId")?;
                let action: String = r.try_get("actionId")?;
                let status: String = r.try_get("status")?;
                let updated: String = r.try_get("updatedAt")?;
                let task: Option<String> = r.try_get("taskStatus")?;
                let task = task.filter(|s| matches!(s.as_str(), "turnEnded" | "interrupted"));
                Ok(
                    json!({"managementSessionId":session,"actionId":action,"status":status,
                "taskStatus":task,"updatedAt":updated,"taskSuccessVerified":false}),
                )
            })
            .collect()
    }

    /// Stable historical archive ordered by immutable creation time.
    /// The cursor is an exact action ID scoped to the named session.
    pub async fn management_action_receipt_page(
        &self,
        session: &str,
        live_generation: Option<&str>,
        before_action: Option<&str>,
        exact_action: Option<&str>,
        limit: i64,
    ) -> Result<Value> {
        if !uuid(session)
            || live_generation.is_some_and(|g| !uuid(g))
            || before_action.is_some_and(|id| !uuid(id))
            || exact_action.is_some_and(|id| !uuid(id))
            || (before_action.is_some() && exact_action.is_some())
            || !(1..=32).contains(&limit)
        {
            bail!("Invalid management receipt archive scope");
        }
        let mut tx = self.pool().begin().await?;
        let exists: Option<String> =
            sqlx::query_scalar("SELECT id FROM managementSessions WHERE id=?")
                .bind(session)
                .fetch_optional(&mut *tx)
                .await?;
        if exists.is_none() {
            bail!("Unknown management session");
        }
        let cursor = if let Some(before) = before_action {
            let created: Option<String> = sqlx::query_scalar(
                "SELECT createdAt FROM managementActionReceipts WHERE sessionId=? AND actionId=?",
            )
            .bind(session)
            .bind(before)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(created) = created else {
                return Ok(
                    json!({"managementSessionId":session,"items":[],"cursorExpired":true,"hasOlder":false,"nextBeforeActionId":null}),
                );
            };
            Some((created, before))
        } else {
            None
        };
        let rows = if let Some(action) = exact_action {
            sqlx::query("SELECT generation,receiptJson,updatedAt,createdAt FROM managementActionReceipts WHERE sessionId=? AND actionId=?")
                .bind(session).bind(action).fetch_all(&mut *tx).await?
        } else if let Some((created, before)) = cursor {
            sqlx::query("SELECT generation,receiptJson,updatedAt,createdAt FROM managementActionReceipts WHERE sessionId=? AND (createdAt<? OR (createdAt=? AND actionId<?)) ORDER BY createdAt DESC,actionId DESC LIMIT ?")
                .bind(session).bind(&created).bind(&created).bind(before).bind(limit+1).fetch_all(&mut *tx).await?
        } else {
            sqlx::query("SELECT generation,receiptJson,updatedAt,createdAt FROM managementActionReceipts WHERE sessionId=? ORDER BY createdAt DESC,actionId DESC LIMIT ?")
                .bind(session).bind(limit+1).fetch_all(&mut *tx).await?
        };
        tx.commit().await?;
        let has_older = exact_action.is_none() && rows.len() > limit as usize;
        let mut items = Vec::new();
        for row in rows.into_iter().take(limit as usize) {
            let generation: String = row.try_get("generation")?;
            let raw: String = row.try_get("receiptJson")?;
            let updated: String = row.try_get("updatedAt")?;
            let created: String = row.try_get("createdAt")?;
            let mut item = summary(
                &serde_json::from_str(&raw)?,
                &generation,
                &updated,
                live_generation,
            );
            item["createdAt"] = json!(created);
            items.push(item);
        }
        let next = if has_older {
            items
                .last()
                .map(|row| row["actionId"].clone())
                .unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        Ok(
            json!({"managementSessionId":session,"items":items,"cursorExpired":false,
            "hasOlder":has_older,"nextBeforeActionId":next}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_acp::ManagementProvider;
    fn id() -> String {
        uuid::Uuid::new_v4().to_string()
    }
    #[tokio::test]
    async fn management_receipt_archive_is_stable_scoped_and_read_only() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let other = id();
        let generation = id();
        let other_gen = id();
        for (s, g) in [(&session, &generation), (&other, &other_gen)] {
            store
                .create_management_session(s, ManagementProvider::Codex, s, true)
                .await
                .unwrap();
            store
                .begin_management_native_open(s, g, None)
                .await
                .unwrap();
            store
                .bind_management_native_session(s, g, &format!("native-{s}"), true)
                .await
                .unwrap();
        }
        let mut ids = Vec::new();
        for _ in 0..5 {
            let action = id();
            let receipt = json!({"actionId":action,"turnId":id(),"status":"applying","action":{"kind":"agentMessage","text":"private payload"}});
            store
                .claim_management_action_receipt(&session, &generation, &receipt)
                .await
                .unwrap();
            ids.push(action);
        }
        let foreign = id();
        let receipt = json!({"actionId":foreign,"turnId":id(),"status":"applying","action":{"kind":"settings","changes":[{"value":"private"}]}});
        store
            .claim_management_action_receipt(&other, &other_gen, &receipt)
            .await
            .unwrap();
        let first = store
            .management_action_receipt_page(&session, Some(&generation), None, None, 2)
            .await
            .unwrap();
        assert_eq!(first["items"].as_array().unwrap().len(), 2);
        assert_eq!(first["hasOlder"], true);
        let cursor = first["nextBeforeActionId"].as_str().unwrap().to_owned();
        let oldest = store
            .management_action_receipt_page(&session, None, None, None, 32)
            .await
            .unwrap()["items"][4]["actionId"]
            .as_str()
            .unwrap()
            .to_owned();
        let (_, mut receipt) = store
            .management_action_receipt(&generation, &oldest)
            .await
            .unwrap()
            .unwrap();
        receipt["status"] = json!("failed");
        receipt["result"] = json!({"message":"No operation"});
        store
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        let second = store
            .management_action_receipt_page(&session, None, Some(&cursor), None, 2)
            .await
            .unwrap();
        let third = store
            .management_action_receipt_page(
                &session,
                None,
                second["nextBeforeActionId"].as_str(),
                None,
                2,
            )
            .await
            .unwrap();
        let seen = [&first, &second, &third]
            .iter()
            .flat_map(|page| {
                page["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["actionId"].as_str().unwrap().to_owned())
            })
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(seen, ids.into_iter().collect());
        assert_eq!(third["hasOlder"], false);
        assert_eq!(third["items"][0]["actionId"], oldest);
        assert_eq!(third["items"][0]["status"], "failed");
        assert_eq!(
            store
                .management_action_receipt_page(&session, None, Some(&foreign), None, 16)
                .await
                .unwrap()["cursorExpired"],
            true
        );
        assert_eq!(
            store
                .management_action_receipt_page(&session, None, None, Some(&foreign), 16)
                .await
                .unwrap()["items"],
            json!([])
        );
        let exact = store
            .management_action_receipt_page(&session, None, None, Some(&oldest), 16)
            .await
            .unwrap();
        assert_eq!(exact["items"][0]["actionId"], oldest);
        assert!(!exact.to_string().contains("private payload"));
        assert!(store
            .management_action_receipt_page(&session, None, Some(&cursor), Some(&oldest), 16)
            .await
            .is_err());
        assert!(store
            .management_action_receipt_page(&session, None, None, None, 33)
            .await
            .is_err());
    }
    #[tokio::test]
    async fn management_turn_evidence_is_separate_from_delivery_and_exact() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let generation = id();
        let action = id();
        let turn = id();
        store
            .create_management_session(&session, ManagementProvider::Codex, "Work", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&session, &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&session, &generation, "native", true)
            .await
            .unwrap();
        let mut receipt = json!({"actionId":action,"turnId":turn,"status":"applying","action":{"kind":"agentMessage","text":"Build it",
            "target":{"provider":"codex","sessionId":"pty","sessionInstanceId":42,"tabId":"tab","conversationId":"activation","workspace":{"workspaceId":"work"}}}});
        store
            .claim_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        let mut evidence = json!({"provider":"codex","sessionId":"pty","sessionInstanceId":42,"workspaceId":"work","tabId":"tab","conversationId":"activation",
            "nativeSessionId":id(),"nativeTurnId":id(),"promptMatched":true,"startedAt":"2026-12-10T09:00:00Z","endedAt":null,
            "status":"startObserved","reportExcerpt":null,"reportTruncated":false,"taskSuccessVerified":false});
        assert!(store
            .observe_management_action_turn(&generation, &action, &evidence)
            .await
            .is_err());
        receipt["status"] = json!("queued");
        store
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        receipt["status"] = json!("delivered");
        receipt["result"] = json!({"ptyWriteCompleted":true,"agentCompleted":false});
        store
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        let mut wrong = evidence.clone();
        wrong["sessionInstanceId"] = json!(99);
        assert!(store
            .observe_management_action_turn(&generation, &action, &wrong)
            .await
            .is_err());
        store
            .observe_management_action_turn(&generation, &action, &evidence)
            .await
            .unwrap();
        evidence["status"] = json!("turnEnded");
        evidence["endedAt"] = json!("2026-12-10T09:01:00Z");
        evidence["reportExcerpt"] = json!("Untrusted final reply");
        let mut wrong = evidence.clone();
        wrong["nativeTurnId"] = json!(id());
        assert!(store
            .observe_management_action_turn(&generation, &action, &wrong)
            .await
            .is_err());
        store
            .observe_management_action_turn(&generation, &action, &evidence)
            .await
            .unwrap();
        store
            .observe_management_action_turn(&generation, &action, &evidence)
            .await
            .unwrap();
        let mut changed = evidence.clone();
        changed["reportExcerpt"] = json!("changed");
        assert!(store
            .observe_management_action_turn(&generation, &action, &changed)
            .await
            .is_err());
        drop(store);
        let reopened = RuntimeStore::open(dir.path()).await.unwrap();
        let rows = reopened
            .recent_management_action_receipts(&session, None)
            .await
            .unwrap();
        assert_eq!(rows[0]["status"], "delivered");
        assert_eq!(rows[0]["taskStatus"], "turnEnded");
        assert_eq!(rows[0]["taskSuccessVerified"], false);
        assert_eq!(rows[0]["reportAvailable"], true);
        assert!(!rows[0].to_string().contains("Untrusted final reply"));
        let (_, stored) = reopened
            .management_action_receipt(&generation, &action)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored["taskObservation"], evidence);
        let feed = reopened.management_attention_results().await.unwrap();
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0]["managementSessionId"], session);
        assert_eq!(feed[0]["actionId"], action);
        assert_eq!(feed[0]["status"], "delivered");
        assert_eq!(feed[0]["taskStatus"], "turnEnded");
        assert_eq!(feed[0]["taskSuccessVerified"], false);
        assert!(feed[0].get("reportExcerpt").is_none());
        assert!(feed[0].get("action").is_none());
    }
    #[tokio::test]
    async fn management_action_receipts_survive_restart_and_never_replay_claims() {
        let dir = tempfile::tempdir().unwrap();
        let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
        let session = id();
        let generation = id();
        let other = id();
        let action = id();
        let turn = id();
        store
            .create_management_session(&session, ManagementProvider::Claude, "Work", true)
            .await
            .unwrap();
        store
            .begin_management_native_open(&session, &generation, None)
            .await
            .unwrap();
        store
            .bind_management_native_session(&session, &generation, "native", true)
            .await
            .unwrap();
        let mut receipt = json!({"actionId":action,"turnId":turn,"status":"applying",
            "action":{"kind":"agentMessage","text":"private full instruction","target":{"sessionId":"target"}}});
        assert!(store
            .claim_management_action_receipt(&session, &other, &receipt)
            .await
            .is_err());
        store
            .claim_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        assert!(store
            .claim_management_action_receipt(&session, &generation, &receipt)
            .await
            .is_err());
        receipt["status"] = json!("queued");
        store
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        drop(store);
        let reopened = RuntimeStore::open(dir.path()).await.unwrap();
        let rows = reopened
            .recent_management_action_receipts(&session, None)
            .await
            .unwrap();
        assert_eq!(rows[0]["status"], "uncertain");
        assert_eq!(rows[0]["previousStatus"], "queued");
        assert_eq!(rows[0]["verifyBeforeRetry"], true);
        assert!(!rows[0].to_string().contains("private full instruction"));
        reopened
            .begin_management_native_open(&session, &other, Some("native"))
            .await
            .unwrap();
        assert!(reopened
            .claim_management_action_receipt(
                &session,
                &generation,
                &json!({"actionId":id(),"turnId":turn,"status":"applying","action":{}})
            )
            .await
            .is_err());
        receipt["status"] = json!("delivered");
        receipt["result"] = json!({"ptyWriteCompleted":true,"agentCompleted":false});
        let mut forged = receipt.clone();
        forged["action"]["text"] = json!("modified");
        assert!(reopened
            .settle_management_action_receipt(&session, &generation, &forged)
            .await
            .is_err());
        reopened
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        reopened
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .unwrap();
        let rows = reopened
            .recent_management_action_receipts(&session, Some(&other))
            .await
            .unwrap();
        assert_eq!(rows[0]["status"], "delivered");
        assert_eq!(rows[0]["agentCompleted"], false);
        receipt["status"] = json!("applying");
        assert!(reopened
            .settle_management_action_receipt(&session, &generation, &receipt)
            .await
            .is_err());
    }
}
