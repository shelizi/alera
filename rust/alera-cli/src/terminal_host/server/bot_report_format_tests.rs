use super::super::bot_worker_dispatch::{outline_instruction, worker_prompt_with};
use super::super::bot_worker_tracking_tests::{hook, working};
use super::super::room_delivery_tests::{add_phone, call, from_phone, let_phone, room};
use alera_core::runtime::{
    BotQuotaPauseKind, BotReportFormat, ManagementMobileAccess, NewBotQuotaPause, NewRoomMessage,
    RoomAuthor, RoomDelivery, RoomTarget, RoomTargetKind,
};
use chrono::Utc;
use serde_json::json;

const NATIVE: &str = "550e8400-e29b-41d4-a716-446655440099";

#[tokio::test]
async fn report_format_defaults_to_outline_validates_and_checks_mobile_access() {
    let mut fixture = room().await;
    let initial = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(initial["room"]["reportFormat"], "outline");
    assert!(initial["room"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "reportFormat"));

    assert!(call(&mut fixture, "setBotReportFormat", json!({}))
        .await
        .is_err());
    assert!(call(
        &mut fixture,
        "setBotReportFormat",
        json!({"format": "brief"})
    )
    .await
    .is_err());

    call(
        &mut fixture,
        "setBotReportFormat",
        json!({"format": "full"}),
    )
    .await
    .unwrap();
    let updated = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(updated["room"]["reportFormat"], "full");

    add_phone(&mut fixture).await;
    for (access, allowed) in [
        (ManagementMobileAccess::Disabled, false),
        (ManagementMobileAccess::ReadOnly, false),
        (ManagementMobileAccess::Control, true),
        (ManagementMobileAccess::Review, true),
    ] {
        let_phone(&fixture, access).await;
        let res = from_phone(
            &mut fixture,
            "setBotReportFormat",
            json!({"format": "outline"}),
        )
        .await;
        assert_eq!(res.is_ok(), allowed, "{access:?} {res:?}");
    }
    let after = call(&mut fixture, "rooms", json!({})).await.unwrap();
    assert_eq!(after["room"]["reportFormat"], "outline");
}

#[test]
fn worker_prompt_with_switches_between_outline_and_full_per_language() {
    let task = "Fix CI";
    let advice = "Combine independent small lookups in one call, read enough context at once, and save long output to a file before reading only the relevant parts.";
    for lang in [
        "traditionalChinese",
        "simplifiedChinese",
        "japanese",
        "english",
    ] {
        let outline = worker_prompt_with(task, BotReportFormat::Outline, lang);
        assert!(outline.starts_with(task));
        assert!(outline.contains("you are that Agent: do the work yourself"));
        assert!(outline.contains(outline_instruction(lang)));
        assert_eq!(outline.matches(advice).count(), 1);
        assert!(!outline.contains("ALERA_SUMMARY"));
    }
    let full = worker_prompt_with(task, BotReportFormat::Full, "traditionalChinese");
    assert!(full.contains("ALERA_SUMMARY"));
    assert_eq!(full.matches(advice).count(), 1);
    assert!(!full.contains(outline_instruction("traditionalChinese")));
}

#[tokio::test]
async fn follow_up_bot_message_attaches_outline_once_without_mutating_chat_text() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .desktop_shared_compare_and_set(
            "general.language",
            &json!("system"),
            &json!("traditionalChinese"),
        )
        .await
        .unwrap();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let mut typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();

    // First Bot instruction attaches the localized outline to PTY only.
    let first = store
        .post_bot_instruction("Lead", &item, "Check the failing test", None, Utc::now())
        .await
        .unwrap();
    assert_eq!(first.text, "Check the failing test");
    store
        .move_room_message(&first.id, RoomDelivery::Queued, RoomDelivery::Sending, None)
        .await
        .unwrap();
    fixture
        .actor
        .type_to_room_worker(&first, &item)
        .await
        .unwrap();
    let (first_bytes, _) = typed().expect("first Bot instruction must be written");
    let first_pty = String::from_utf8_lossy(&first_bytes);
    assert!(first_pty.contains("Check the failing test"), "{first_pty}");
    assert!(
        first_pty.contains(outline_instruction("traditionalChinese")),
        "{first_pty}"
    );
    let stored_first = store.room_message(&first.id).await.unwrap().unwrap();
    assert_eq!(stored_first.text, "Check the failing test");
    assert_eq!(
        store.bot_report_format_sent(&item.id).await.unwrap(),
        Some(BotReportFormat::Outline)
    );

    // Second Bot instruction for the same assignment must NOT repeat the outline block.
    fixture
        .actor
        .agent_presence
        .invalidate_management_input("recipient");
    let second = store
        .post_bot_instruction("Lead", &item, "Also check lint", None, Utc::now())
        .await
        .unwrap();
    store
        .move_room_message(
            &second.id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    fixture
        .actor
        .type_to_room_worker(&second, &item)
        .await
        .unwrap();
    let (second_bytes, _) = typed().expect("second Bot instruction must be written");
    let second_pty = String::from_utf8_lossy(&second_bytes);
    assert!(second_pty.contains("Also check lint"), "{second_pty}");
    assert!(
        !second_pty.contains(outline_instruction("traditionalChinese")),
        "follow-up must not repeat outline: {second_pty}"
    );
}

#[tokio::test]
async fn user_message_and_full_mode_do_not_attach_outline() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    store
        .desktop_shared_compare_and_set("general.language", &json!("system"), &json!("english"))
        .await
        .unwrap();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let mut typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();

    // User-authored message in the room never gets an outline suffix.
    let user_msg = store
        .post_room_message(
            NewRoomMessage {
                id: uuid::Uuid::new_v4().to_string(),
                project_id: Some("project".into()),
                workspace_id: Some("workspace".into()),
                text: "Thanks, keep going".into(),
                reply_to: None,
                target: Some(RoomTarget {
                    kind: RoomTargetKind::Assignment,
                    id: item.id.clone(),
                    name: "Worker".into(),
                }),
                attachments: vec![],
            },
            Utc::now(),
        )
        .await
        .unwrap();
    assert_eq!(user_msg.author, RoomAuthor::User);
    store
        .move_room_message(
            &user_msg.id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    fixture
        .actor
        .type_to_room_worker(&user_msg, &item)
        .await
        .unwrap();
    let (user_bytes, _) = typed().expect("user message must be written");
    let user_pty = String::from_utf8_lossy(&user_bytes);
    assert!(
        !user_pty.contains(outline_instruction("english")),
        "{user_pty}"
    );
    assert_eq!(store.bot_report_format_sent(&item.id).await.unwrap(), None);

    // Switching to full mode before the first Bot instruction locks this
    // assignment to full and attaches no outline text.
    fixture
        .actor
        .agent_presence
        .invalidate_management_input("recipient");
    store
        .set_bot_report_format(BotReportFormat::Full)
        .await
        .unwrap();
    let bot_msg = store
        .post_bot_instruction("Lead", &item, "Check build", None, Utc::now())
        .await
        .unwrap();
    store
        .move_room_message(
            &bot_msg.id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    fixture
        .actor
        .type_to_room_worker(&bot_msg, &item)
        .await
        .unwrap();
    let (bot_bytes, _) = typed().expect("bot message must be written");
    let bot_pty = String::from_utf8_lossy(&bot_bytes);
    assert!(
        !bot_pty.contains(outline_instruction("english")),
        "{bot_pty}"
    );
    assert_eq!(
        store.bot_report_format_sent(&item.id).await.unwrap(),
        Some(BotReportFormat::Full)
    );

    // Switching back to outline afterwards does not alter the running assignment.
    fixture
        .actor
        .agent_presence
        .invalidate_management_input("recipient");
    store
        .set_bot_report_format(BotReportFormat::Outline)
        .await
        .unwrap();
    let later = store
        .post_bot_instruction("Lead", &item, "One more thing", None, Utc::now())
        .await
        .unwrap();
    store
        .move_room_message(&later.id, RoomDelivery::Queued, RoomDelivery::Sending, None)
        .await
        .unwrap();
    fixture
        .actor
        .type_to_room_worker(&later, &item)
        .await
        .unwrap();
    let (later_bytes, _) = typed().expect("later bot message must be written");
    let later_pty = String::from_utf8_lossy(&later_bytes);
    assert!(
        !later_pty.contains(outline_instruction("english")),
        "running full-mode assignment must stay full: {later_pty}"
    );
}

#[tokio::test]
async fn quota_resume_instruction_does_not_attach_outline() {
    let mut fixture = working("claude").await;
    hook(&mut fixture, "claude", NATIVE, "Stop", "").await;
    let store = fixture.actor.runtime_store.clone();
    let now = Utc::now();
    let item = store.bot_assignment("assignment").await.unwrap().unwrap();
    let (pause, _) = store
        .record_bot_quota_pause(
            NewBotQuotaPause {
                assignment_id: item.id.clone(),
                bot_id: item.bot_id.clone(),
                chat_id: item.chat_id.clone(),
                kind: BotQuotaPauseKind::QuotaExhausted,
                reason: "quota limit".into(),
                resets_at: Some(now),
                reset_text: Some("now".into()),
                menu_open: false,
                session_id: item.session_id.clone(),
                session_instance: item.session_instance,
                tab_id: item.tab_id.clone(),
                conversation_id: item.conversation_id.clone(),
                account_key: None,
            },
            now,
        )
        .await
        .unwrap();
    assert!(store
        .claim_quota_resume(&item.id, pause.pause_epoch, now)
        .await
        .unwrap());
    let resume = store
        .post_bot_instruction(
            "Lead",
            &item,
            "Quota reset time has been reached. Continue your previous work.",
            None,
            now,
        )
        .await
        .unwrap();
    store
        .set_quota_resume_message_id(&item.id, pause.pause_epoch, &resume.id, now)
        .await
        .unwrap();
    store
        .move_room_message(
            &resume.id,
            RoomDelivery::Queued,
            RoomDelivery::Sending,
            None,
        )
        .await
        .unwrap();
    let mut typed = fixture
        .actor
        .sessions
        .get_mut("recipient")
        .unwrap()
        .capture_test_input();
    fixture
        .actor
        .type_to_room_worker(&resume, &item)
        .await
        .unwrap();
    let (bytes, _) = typed().expect("resume message must be written");
    let text = String::from_utf8_lossy(&bytes);
    assert!(!text.contains(outline_instruction("english")), "{text}");
    assert_eq!(store.bot_report_format_sent(&item.id).await.unwrap(), None);
}
