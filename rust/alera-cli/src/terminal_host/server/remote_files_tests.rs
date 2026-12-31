use super::*;
use alera_core::runtime::{NewRemoteRoomWork, RoomDelivery};

const TARGET: &str = r#"["account","studio","key"]"#;

async fn sending(store: &RuntimeStore, command: &str) -> RemoteOutgoingFile {
    let work = NewRemoteRoomWork {
        message_id: command.into(),
        target: TARGET.into(),
        runtime_id: "studio".into(),
        project_id: "p1".into(),
        host_name: "Studio".into(),
        project_name: "website".into(),
        workspace_name: "main".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
        text: "Look at this".into(),
        body: json!({"commandId":command}).to_string(),
        lead: None,
    };
    let file = NewRemoteOutgoingFile {
        command: command.into(),
        file_id: file_id(command, 0),
        slot: 0,
        name: "shot.png".into(),
        local_path: "/tmp/shot.png".into(),
        upload_id: None,
        expected_size: 1000,
        expected_sha256: "a".repeat(64),
        is_image: true,
    };
    store
        .begin_remote_room_work_with_files(&work, Vec::new(), &[file], Utc::now())
        .await
        .unwrap();
    store.begin_remote_send(TARGET, command).await.unwrap();
    store
        .remote_outgoing_files(command)
        .await
        .unwrap()
        .remove(0)
}

#[tokio::test]
async fn files_that_were_cut_off_go_on_and_refused_ones_can_be_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    let (sender, _commands) = tokio::sync::mpsc::unbounded_channel();
    let inbox = sender.downgrade();
    let delivery = |command: &'static str| {
        let store = store.clone();
        async move { store.room_message(command).await.unwrap().unwrap().delivery }
    };

    let file = sending(&store, "paused").await;
    for error in [
        PeerError::Offline,
        PeerError::Told("offset_mismatch".into()),
    ] {
        interrupted(&store, TARGET, ("paused", 1), &file, 400, &error, &inbox).await;
        let kept = &store.remote_outgoing_files("paused").await.unwrap()[0];
        assert_eq!((kept.state.as_str(), kept.sent_bytes), ("pending", 400));
        assert_eq!(delivery("paused").await, Some(RoomDelivery::Sending));
        let asked = store.remote_pending(TARGET).await.unwrap();
        assert_eq!(asked, [("paused".to_owned(), 0, 1)]);
    }

    let file = sending(&store, "refused").await;
    let error = PeerError::Told("storage_full".into());
    interrupted(&store, TARGET, ("refused", 1), &file, 0, &error, &inbox).await;
    let kept = &store.remote_outgoing_files("refused").await.unwrap()[0];
    assert_eq!(kept.state, "failed");
    assert!(kept.problem.as_deref().unwrap().contains("shot.png"));
    assert_eq!(delivery("refused").await, Some(RoomDelivery::Failed));
    assert_eq!(store.remote_pending(TARGET).await.unwrap().len(), 1);
    let again = store.retry_remote_room_work("refused").await;
    assert!(again.unwrap().is_some());
}

#[test]
fn nothing_else_asks_a_computer_that_is_getting_files() {
    let target = "computer of this test";
    let guard = InFlightGuard::try_acquire("files of this test", target).unwrap();
    assert!(sends_to(target) && !sends_to("another one"));
    assert!(InFlightGuard::try_acquire("files of this test", target).is_none());
    drop(guard);
    assert!(!sends_to(target));
}

#[tokio::test]
async fn questions_and_files_for_one_computer_take_turns() {
    let target = "computer that is asked";
    let question = ask_turn(target).await.unwrap();
    // One for another computer does not wait.
    assert!(ask_turn("another computer").await.is_some());
    let files = InFlightGuard::try_acquire("files that wait", target).unwrap();
    assert!(ask_turn(target).await.is_none());
    let mut ended = Box::pin(questions_ended(target));
    assert!(tokio::time::timeout(Duration::from_millis(1), &mut ended)
        .await
        .is_err());
    drop(question);
    ended.await;
    drop(files);
    assert!(ask_turn(target).await.is_some());
}

#[test]
fn only_an_answer_that_moves_the_file_forward_is_believed() {
    let told = |bytes: Value| next_offset(&json!({"receivedBytes":bytes}), 512, 1000);
    assert_eq!(told(json!(512)), Some(512));
    for wrong in [
        json!(0),
        json!(511),
        json!(1000),
        json!(u64::MAX),
        json!(null),
    ] {
        assert_eq!(told(wrong), None);
    }
    assert_eq!(
        next_offset(&json!({"receivedBytes":1000}), 1000, 1000),
        None
    );
}
