use super::*;

#[tokio::test]
async fn coordinator_inbox_index_preserves_filter_order_and_read_only_polling() {
    use super::orchestration_message_store::{
        COORDINATOR_INBOX_QUERY_SUFFIX, MESSAGE_EXPIRY_EXISTS_SQL,
    };

    let (dir, store) = store().await;
    // A large ordinary unread backlog and human questions are not
    // coordinator work, even if addressed to the same terminal.
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<511) \
         INSERT INTO orchestrationMessages(id,from_handle,to_handle,subject,body,type,payload) \
         SELECT printf('ordinary-%04d',n),'worker','coord','normal',hex(zeroblob(4096)), \
           CASE WHEN n%2=0 THEN 'status' ELSE 'decision_gate' END,'{\"question\":\"human?\"}' FROM seq"
    ).execute(store.pool()).await.unwrap();
    for (id, recipient, kind, payload, read, state, expiry) in [
        (
            "gate",
            "coord",
            "decision_gate",
            Some("{\"taskId\":\"task-1\"}"),
            0,
            "queued",
            None,
        ),
        (
            "heartbeat",
            "coord",
            "heartbeat",
            None,
            0,
            "delivered",
            None,
        ),
        (
            "done",
            "coord",
            "worker_done",
            None,
            0,
            "queued",
            Some("2999-01-01 00:00:00"),
        ),
        ("escalation", "coord", "escalation", None, 0, "queued", None),
        (
            "bad-json",
            "coord",
            "decision_gate",
            Some("{broken"),
            0,
            "queued",
            None,
        ),
        (
            "empty-task",
            "coord",
            "decision_gate",
            Some("{\"taskId\":\"\"}"),
            0,
            "queued",
            None,
        ),
        (
            "null-task",
            "coord",
            "decision_gate",
            Some("{\"taskId\":null}"),
            0,
            "queued",
            None,
        ),
        ("other", "elsewhere", "worker_done", None, 0, "queued", None),
        ("read", "coord", "worker_done", None, 1, "read", None),
        (
            "obsolete",
            "coord",
            "worker_done",
            None,
            0,
            "obsolete",
            Some("2020-01-01 00:00:00"),
        ),
        (
            "expired",
            "coord",
            "heartbeat",
            None,
            0,
            "expired",
            Some("2020-01-01 00:00:00"),
        ),
        (
            "due",
            "coord",
            "worker_done",
            None,
            0,
            "queued",
            Some("2020-01-01 00:00:00"),
        ),
        (
            "due-other",
            "elsewhere",
            "status",
            None,
            0,
            "delivered",
            Some("2020-01-01 00:00:00"),
        ),
    ] {
        sqlx::query("INSERT INTO orchestrationMessages(id,from_handle,to_handle,subject,type,payload,read,state,expires_at) VALUES (?,'worker',?,'work',?,?,?,?,?)")
            .bind(id).bind(recipient).bind(kind).bind(payload).bind(read).bind(state).bind(expiry)
            .execute(store.pool()).await.unwrap();
    }
    let expected = vec!["gate", "heartbeat", "done", "escalation"];
    let actual = store
        .unread_orchestration_coordinator_messages("coord")
        .await
        .unwrap();
    assert_eq!(
        actual.iter().map(|msg| msg.id.as_str()).collect::<Vec<_>>(),
        expected
    );
    let legacy_ids:Vec<String>=sqlx::query_scalar(
        "SELECT id FROM orchestrationMessages NOT INDEXED WHERE to_handle = 'coord' AND read = 0 \
         AND state NOT IN ('expired','obsolete') AND (type IN ('worker_done','heartbeat','escalation') \
         OR (type = 'decision_gate' AND CASE WHEN payload IS NOT NULL AND json_valid(payload) \
         THEN COALESCE(json_extract(payload, '$.taskId'), '') != '' ELSE 0 END)) ORDER BY sequence"
    ).fetch_all(store.pool()).await.unwrap();
    assert_eq!(legacy_ids, expected);
    for id in ["due", "due-other"] {
        assert_eq!(
            store
                .orchestration_message_by_id(id)
                .await
                .unwrap()
                .unwrap()
                .state,
            "expired"
        );
    }
    assert_eq!(
        store
            .orchestration_message_by_id("obsolete")
            .await
            .unwrap()
            .unwrap()
            .state,
        "obsolete"
    );
    assert_eq!(
        store
            .orchestration_message_by_id("done")
            .await
            .unwrap()
            .unwrap()
            .state,
        "queued"
    );

    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN SELECT id,body,payload {COORDINATOR_INBOX_QUERY_SUFFIX}"
    )))
    .bind("coord")
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|(_, _, _, detail)| detail.contains("orchestrationMessagesCoordinatorInboxIdx")),
        "{plan:?}"
    );
    assert!(
        !plan
            .iter()
            .any(|(_, _, _, detail)| detail.contains("TEMP B-TREE")),
        "{plan:?}"
    );
    let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "EXPLAIN QUERY PLAN {MESSAGE_EXPIRY_EXISTS_SQL}"
    )))
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert!(
        plan.iter()
            .any(|(_, _, _, detail)| detail.contains("orchestrationMessagesExpiryIdx")),
        "{plan:?}"
    );

    // Verify a database upgraded from the previous schema can rebuild
    // both indexes even with malformed legacy JSON already stored.
    for name in [
        "orchestrationMessagesCoordinatorInboxIdx",
        "orchestrationMessagesExpiryIdx",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP INDEX {name}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    store.pool().close().await;
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    let ids = actual.into_iter().map(|m| m.id).collect::<Vec<_>>();
    reopened
        .mark_orchestration_messages_read(&ids)
        .await
        .unwrap();

    // An unrelated writer holds the SQLite write reservation; all empty
    // coordinator polls and ordinary inbox/outbox reads must still finish.
    let writer = reopened.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    // A write would fail after the 15 second busy timeout. Three seconds only
    // measured how busy the computer was.
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        for _ in 0..16 {
            assert!(reopened
                .unread_orchestration_coordinator_messages("coord")
                .await
                .unwrap()
                .is_empty());
        }
        let general = reopened
            .unread_orchestration_messages("coord", None)
            .await
            .unwrap();
        assert_eq!(general.len(), 515); // ordinary backlog + three non-actionable gates
        assert!(general.iter().all(|message| !message.read));
        assert_eq!(
            reopened
                .all_orchestration_messages_from_handle("worker", 1)
                .await
                .unwrap()
                .len(),
            1
        );
    })
    .await
    .expect("no due expiry should not need SQLite's write reservation");
    writer.rollback().await.unwrap();
}

#[tokio::test]
async fn message_ack_batches_use_one_bind_and_do_not_rewrite_read_rows() {
    let (_dir, store) = store().await;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (SELECT 0 UNION ALL SELECT n+1 FROM seq WHERE n<255) \
         INSERT INTO orchestrationMessages(id,from_handle,to_handle,subject,type) \
         SELECT printf('batch-%04d',n),'worker','coord','work','heartbeat' FROM seq",
    )
    .execute(store.pool())
    .await
    .unwrap();

    let unusual = "id-\"quote\"-\\slash-中文字".to_owned();
    for (id, state, read) in [
        (unusual.as_str(), "queued", 0),
        ("already-read", "read", 1),
        ("obsolete-unread", "obsolete", 0),
        ("obsolete-read", "obsolete", 1),
        ("expired", "expired", 0),
        ("legacy-flag", "read", 2),
        ("read-flag-only", "queued", 1),
        ("untouched", "queued", 0),
    ] {
        sqlx::query("INSERT INTO orchestrationMessages(id,from_handle,to_handle,subject,type,state,read) VALUES (?,'worker','coord','work','heartbeat',?,?)")
            .bind(id).bind(state).bind(read).execute(store.pool()).await.unwrap();
    }
    sqlx::query("CREATE TABLE ack_audit(id TEXT,kind TEXT)")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("CREATE TRIGGER ack_read AFTER UPDATE OF read ON orchestrationMessages BEGIN INSERT INTO ack_audit VALUES(NEW.id,'read'); END")
        .execute(store.pool()).await.unwrap();
    sqlx::query("CREATE TRIGGER ack_delivery AFTER UPDATE OF delivered_at ON orchestrationMessages BEGIN INSERT INTO ack_audit VALUES(NEW.id,'delivery'); END")
        .execute(store.pool()).await.unwrap();

    let mut ids: Vec<String> = (0..256).map(|n| format!("batch-{n:04}")).collect();
    ids.extend([
        unusual.clone(),
        "already-read".into(),
        "obsolete-unread".into(),
        "obsolete-read".into(),
        "expired".into(),
        "legacy-flag".into(),
        "read-flag-only".into(),
    ]);
    // >32,766 IDs: no large dynamic placeholder list, duplicate IDs are
    // harmless, and missing IDs must not cause an error.
    ids.extend((0..33_000).map(|n| format!("missing-{n}")));
    ids.extend([unusual.clone(), "batch-0000".into()]);
    store
        .mark_orchestration_messages_delivered(&ids)
        .await
        .unwrap();
    let delivered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ack_audit WHERE kind='delivery'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(delivered, 263);
    assert!(
        !store
            .orchestration_message_by_id(&unusual)
            .await
            .unwrap()
            .unwrap()
            .read
    );

    store.mark_orchestration_messages_read(&ids).await.unwrap();
    let writes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ack_audit WHERE kind='read'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(writes, 261); // 256 new + five non-normalized rows
    store.mark_orchestration_messages_read(&ids).await.unwrap();
    store
        .mark_orchestration_messages_read(std::slice::from_ref(&unusual))
        .await
        .unwrap();
    store.mark_orchestration_messages_read(&[]).await.unwrap();
    store
        .mark_orchestration_messages_delivered(&[])
        .await
        .unwrap();
    let retried: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ack_audit WHERE kind='read'")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(retried, writes);
    for (id, state) in [
        (unusual.as_str(), "read"),
        ("already-read", "read"),
        ("obsolete-unread", "obsolete"),
        ("obsolete-read", "obsolete"),
        ("expired", "read"),
        ("legacy-flag", "read"),
        ("read-flag-only", "read"),
    ] {
        let message = store
            .orchestration_message_by_id(id)
            .await
            .unwrap()
            .unwrap();
        assert!(message.read);
        assert_eq!(message.state, state);
        assert!(message.delivered_at.is_some());
    }
    let untouched = store
        .orchestration_message_by_id("untouched")
        .await
        .unwrap()
        .unwrap();
    assert!(!untouched.read);
    assert!(untouched.delivered_at.is_none());
}
