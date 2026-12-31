use super::super::{
    bot_assignment_models::{BotAssignmentEvent, NewBotAssignment, USER_ASSIGNMENTS},
    peer_files_store::{
        insert_outgoing_files, NewPeerIncomingFile, NewPeerPendingDispatch, NewRemoteOutgoingFile,
    },
    room_store::RoomDelivery,
    RuntimeStore,
};
use chrono::{Duration, Utc};

fn uuid_str() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn pending(
    source: &str,
    command: &str,
    assignment: &str,
    message: &str,
    expires_at: chrono::DateTime<Utc>,
) -> NewPeerPendingDispatch {
    NewPeerPendingDispatch {
        source: source.into(),
        command: command.into(),
        assignment_id: assignment.into(),
        message_id: message.into(),
        project_id: "project".into(),
        workspace_id: "workspace".into(),
        profile_id: "worker".into(),
        text: "Check attached file".into(),
        body: format!(r#"{{"commandId":"{command}"}}"#),
        expires_at,
        files: vec![
            NewPeerIncomingFile {
                file_id: uuid_str(),
                slot: 0,
                original_name: "one.png".into(),
                safe_name: "one.png".into(),
                rel_path: format!("{assignment}/{message}/one.png"),
                expected_size: 100,
                expected_sha256: "a".repeat(64),
                is_image: true,
            },
            NewPeerIncomingFile {
                file_id: uuid_str(),
                slot: 1,
                original_name: "two.txt".into(),
                safe_name: "two.txt".into(),
                rel_path: format!("{assignment}/{message}/two.txt"),
                expected_size: 50,
                expected_sha256: "b".repeat(64),
                is_image: false,
            },
        ],
    }
}

async fn store_with_project(dir: &tempfile::TempDir) -> RuntimeStore {
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let now = Utc::now();
    store
        .upsert_project(super::super::models::Project {
            id: "project".into(),
            name: "Project".into(),
            repo_path: dir.path().to_string_lossy().into(),
            created_at: now,
            updated_at: now,
            kind: super::super::models::ProjectKind::Folder,
        })
        .await
        .unwrap();
    store
}

#[tokio::test]
async fn pending_dispatch_gates_assignment_until_all_files_are_ready() {
    let dir = tempfile::Builder::new()
        .prefix("peer-store-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let source = r#"["account","laptop","key-1"]"#;
    let cmd = uuid_str();
    let assignment = uuid_str();
    let message = uuid_str();
    let new = pending(
        source,
        &cmd,
        &assignment,
        &message,
        now + Duration::hours(24),
    );

    store.note_peer_start("account", "laptop").await.unwrap();
    let (created, first) = store.create_peer_pending_dispatch(&new, now).await.unwrap();
    assert!(first);
    assert_eq!(created.state, "waiting");
    assert_eq!(store.peer_source_reserved_bytes(source).await.unwrap(), 150);
    assert_eq!(
        store.peer_counts("account", "laptop").await.unwrap(),
        (1, 1)
    );
    assert!(store
        .peer_command_rekeyed("account", "laptop", "key-2", &cmd)
        .await
        .unwrap());

    // Host restart recovery must leave waiting attachment messages alone.
    store.settle_interrupted_room_messages().await.unwrap();
    let msg = store.room_message(&message).await.unwrap().unwrap();
    assert_eq!(msg.delivery, None);

    // Replaying creation does not create a second record.
    let (_, second) = store.create_peer_pending_dispatch(&new, now).await.unwrap();
    assert!(!second);

    // First ready file appears in roomAttachments immediately for preview.
    let all_ready_1 = store
        .mark_peer_incoming_file_ready(
            source,
            &cmd,
            &new.files[0].file_id,
            "/tmp/one.png",
            true,
            now,
        )
        .await
        .unwrap();
    assert!(!all_ready_1);
    let shown = store.room_attachments(&[message.as_str()]).await.unwrap();
    assert_eq!(shown[&message].len(), 1);
    assert!(shown[&message][0].image);
    assert!(!shown[&message][0].deleted);

    // Promotion refuses until every file is ready.
    let work = NewBotAssignment {
        id: assignment.clone(),
        bot_id: USER_ASSIGNMENTS.into(),
        chat_id: String::new(),
        title: None,
        task: "Check attached file".into(),
        project_id: "project".into(),
        workspace_id: "workspace".into(),
        workspace_instance_id: "inst".into(),
        workspace_name: "main".into(),
        profile_id: "worker".into(),
        profile_name: "Worker".into(),
        agent_type: "codex".into(),
    };
    assert!(store
        .promote_peer_pending_dispatch(source, &cmd, work.clone(), now)
        .await
        .is_err());

    let all_ready_2 = store
        .mark_peer_incoming_file_ready(
            source,
            &cmd,
            &new.files[1].file_id,
            "/tmp/two.txt",
            false,
            now,
        )
        .await
        .unwrap();
    assert!(all_ready_2);

    // First promotion creates botAssignments + peerCommands; second returns None.
    let started = store
        .promote_peer_pending_dispatch(source, &cmd, work.clone(), now)
        .await
        .unwrap();
    assert!(started.is_some());
    assert!(store
        .promote_peer_pending_dispatch(source, &cmd, work, now)
        .await
        .unwrap()
        .is_none());
    let msg = store.room_message(&message).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Sending));
    assert_eq!(
        store.peer_counts("account", "laptop").await.unwrap(),
        (1, 1)
    );

    // After assignment ends and retention passes, filenames stay with deleted=true.
    store
        .advance_bot_assignment(&assignment, BotAssignmentEvent::Stopped, now)
        .await
        .unwrap();
    let pruned_early = store
        .prune_expired_peer_incoming_files(now - Duration::days(7), now)
        .await
        .unwrap();
    assert!(pruned_early.is_empty());

    let pruned = store
        .prune_expired_peer_incoming_files(now + Duration::seconds(1), now + Duration::days(8))
        .await
        .unwrap();
    assert_eq!(pruned, vec![assignment]);
    let after = store.room_attachments(&[message.as_str()]).await.unwrap();
    assert_eq!(after[&message].len(), 2);
    assert!(after[&message]
        .iter()
        .all(|item| item.deleted && !item.image && item.path.is_empty()));
    assert_eq!(store.peer_source_reserved_bytes(source).await.unwrap(), 0);
}

#[tokio::test]
async fn pending_dispatch_expires_and_outgoing_files_track_progress() {
    let dir = tempfile::Builder::new()
        .prefix("peer-expire-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let source = r#"["account","laptop","key-1"]"#;
    let cmd = uuid_str();
    let assignment = uuid_str();
    let message = uuid_str();
    let new = pending(
        source,
        &cmd,
        &assignment,
        &message,
        now - Duration::minutes(1),
    );
    store
        .create_peer_pending_dispatch(&new, now - Duration::hours(25))
        .await
        .unwrap();
    let expired = store.expire_peer_pending_dispatches(now).await.unwrap();
    assert_eq!(expired, vec![(assignment, message.clone())]);
    assert_eq!(store.peer_source_reserved_bytes(source).await.unwrap(), 0);
    assert_eq!(
        store.peer_counts("account", "laptop").await.unwrap(),
        (0, 0)
    );
    let msg = store.room_message(&message).await.unwrap().unwrap();
    assert_eq!(msg.delivery, Some(RoomDelivery::Failed));
    assert_eq!(
        msg.problem.as_deref(),
        Some("The files did not finish arriving within 24 hours.")
    );
    // The other computer still gets the code.
    let ended = store
        .peer_pending_dispatch(source, &cmd)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ended.problem.as_deref(), Some("attachments_expired"));

    let out_cmd = uuid_str();
    let file_id = uuid_str();
    let mut tx = store.begin_write().await.unwrap();
    insert_outgoing_files(
        &mut tx,
        &[NewRemoteOutgoingFile {
            command: out_cmd.clone(),
            file_id: file_id.clone(),
            slot: 0,
            name: "patch.diff".into(),
            local_path: "/tmp/patch.diff".into(),
            upload_id: None,
            expected_size: 4096,
            expected_sha256: "c".repeat(64),
            is_image: false,
        }],
        now,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    store
        .update_remote_outgoing_file(&out_cmd, &file_id, 2048, "sending", None, now)
        .await
        .unwrap();
    let listed = store.remote_outgoing_files(&out_cmd).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].sent_bytes, 2048);
    assert_eq!(listed[0].state, "sending");
    // Serializing outgoing metadata never exposes local paths or upload IDs.
    let serialized = serde_json::to_string(&listed[0]).unwrap();
    assert!(!serialized.contains("/tmp/patch.diff"));
    assert!(!serialized.contains("uploadId"));
}

#[tokio::test]
async fn only_a_dispatch_without_an_agent_can_end_and_release_its_space() {
    let dir = tempfile::Builder::new()
        .prefix("peer-end-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let source = r#"["account","laptop","key-1"]"#;
    let (cmd, assignment, message) = (uuid_str(), uuid_str(), uuid_str());
    let new = pending(
        source,
        &cmd,
        &assignment,
        &message,
        now + Duration::hours(24),
    );
    store.create_peer_pending_dispatch(&new, now).await.unwrap();
    for file in &new.files {
        store
            .mark_peer_incoming_file_ready(source, &cmd, &file.file_id, "/tmp/file", false, now)
            .await
            .unwrap();
    }
    let work = NewBotAssignment {
        id: assignment.clone(),
        bot_id: USER_ASSIGNMENTS.into(),
        chat_id: String::new(),
        title: None,
        task: "Check attached file".into(),
        project_id: "project".into(),
        workspace_id: "workspace".into(),
        workspace_instance_id: "inst".into(),
        workspace_name: "main".into(),
        profile_id: "worker".into(),
        profile_name: "Worker".into(),
        agent_type: "codex".into(),
    };
    store
        .promote_peer_pending_dispatch(source, &cmd, work, now)
        .await
        .unwrap()
        .unwrap();
    let end = || store.end_peer_pending_dispatch(source, &cmd, "failed", Some("refused"), now);
    assert_eq!(end().await.unwrap(), None);
    let message_state = || async {
        let found = store.room_message(&message).await.unwrap().unwrap();
        found.delivery
    };
    assert_eq!(message_state().await, Some(RoomDelivery::Sending));
    assert_eq!(store.peer_source_reserved_bytes(source).await.unwrap(), 150);

    store
        .forget_unstarted_peer_work(&assignment, &message)
        .await
        .unwrap();
    assert_eq!(end().await.unwrap(), Some((assignment, message.clone())));
    // A start that was refused takes its message along, and ending keeps it gone.
    assert!(store.room_message(&message).await.unwrap().is_none());
    assert_eq!(store.peer_source_reserved_bytes(source).await.unwrap(), 0);
    let ended = store.peer_pending_dispatch(source, &cmd).await.unwrap();
    assert_eq!(ended.unwrap().state, "failed");
}

#[tokio::test]
async fn cancelled_dispatches_count_for_the_daily_limit() {
    let dir = tempfile::Builder::new()
        .prefix("peer-daily-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let source = r#"["account","laptop","key-1"]"#;
    for count in 1..=3 {
        let cmd = uuid_str();
        let new = pending(
            source,
            &cmd,
            &uuid_str(),
            &uuid_str(),
            now + Duration::hours(24),
        );
        store.note_peer_start("account", "laptop").await.unwrap();
        store.create_peer_pending_dispatch(&new, now).await.unwrap();
        assert_eq!(
            store.peer_counts("account", "laptop").await.unwrap(),
            (1, count)
        );
        let (_, message) = store
            .end_peer_pending_dispatch(source, &cmd, "cancelled", None, now)
            .await
            .unwrap()
            .unwrap();
        let message = store.room_message(&message).await.unwrap().unwrap();
        assert_eq!(message.delivery, Some(RoomDelivery::Cancelled));
        assert_eq!(
            store.peer_counts("account", "laptop").await.unwrap(),
            (0, count)
        );
    }
}

#[tokio::test]
async fn files_of_a_cancelled_dispatch_are_shown_as_removed() {
    let dir = tempfile::Builder::new()
        .prefix("peer-removed-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let source = r#"["account","laptop","key-1"]"#;
    let (cmd, message) = (uuid_str(), uuid_str());
    let new = pending(
        source,
        &cmd,
        &uuid_str(),
        &message,
        now + Duration::hours(24),
    );
    store.create_peer_pending_dispatch(&new, now).await.unwrap();
    store
        .mark_peer_incoming_file_ready(
            source,
            &cmd,
            &new.files[0].file_id,
            "/tmp/one.png",
            true,
            now,
        )
        .await
        .unwrap();
    store
        .end_peer_pending_dispatch(source, &cmd, "cancelled", None, now)
        .await
        .unwrap()
        .unwrap();
    let shown = store.room_attachments(&[message.as_str()]).await.unwrap();
    let [file] = shown[&message].as_slice() else {
        panic!("{shown:?}");
    };
    assert_eq!(file.name, "one.png");
    assert!(file.deleted && !file.image && file.path.is_empty());
}

#[tokio::test]
async fn waiting_work_is_found_by_its_computer_whatever_its_key() {
    let dir = tempfile::Builder::new()
        .prefix("peer-waiting-")
        .tempdir()
        .unwrap();
    let store = store_with_project(&dir).await;
    let now = Utc::now();
    let sources = [
        r#"["account","laptop","key-1"]"#,
        r#"["account","laptop","key-2"]"#,
        r#"["account","studio","key"]"#,
        r#"["other","laptop","key"]"#,
    ];
    for source in sources {
        let until = now + Duration::hours(24);
        let new = pending(source, &uuid_str(), &uuid_str(), &uuid_str(), until);
        store.create_peer_pending_dispatch(&new, now).await.unwrap();
    }
    for (account, runtime, count) in [
        (Some("account"), Some("laptop"), 2),
        (Some("account"), None, 3),
        (None, None, 4),
    ] {
        let found = store.waiting_peer_work(account, runtime).await.unwrap();
        assert_eq!(found.len(), count);
        assert_eq!(found[0].title, "Check attached file");
    }
    let found = store.waiting_peer_work(Some("account"), Some("studio"));
    let found = found.await.unwrap();
    assert_eq!(found.len(), 1);
    let studio = &found[0];
    let ended = Some("stopped");
    store
        .end_peer_pending_dispatch(&studio.source, &studio.command_id, "cancelled", ended, now)
        .await
        .unwrap()
        .unwrap();
    let left = store.waiting_peer_work(None, None).await.unwrap();
    assert_eq!(left.len(), 3);
}
