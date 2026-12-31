use super::super::agent_key_screen::{
    classify_screen, encode_keys, is_dismiss_only, redact_secret_text, render_terminal_screen,
    ScreenDecision,
};
use super::super::bot_work_requests_tests::tool;
use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::working;
use crate::terminal_host::buffer::ScrollbackBuffer;
use serde_json::json;
use std::path::PathBuf;

async fn setup_lead_with_screen(
    raw: &[u8],
) -> (Fixture, Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>) {
    let mut fixture = working("claude").await;
    let store = fixture.actor.runtime_store.clone();
    sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,?) ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
        .bind(&fixture.bot)
        .execute(store.pool())
        .await
        .unwrap();
    let project_path = fixture.dir.path().join("registered-project");
    std::fs::create_dir_all(&project_path).unwrap();
    let path_str = project_path.to_string_lossy().to_string();
    sqlx::query("UPDATE projects SET repoPath=? WHERE id='project'")
        .bind(&path_str)
        .execute(store.pool())
        .await
        .unwrap();
    let session = fixture.actor.sessions.get_mut("recipient").unwrap();
    session.buffer = ScrollbackBuffer::new(8192, raw);
    let capture = session.capture_test_input();
    (fixture, capture)
}

async fn latest_room_notes(fixture: &Fixture) -> Vec<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT text FROM roomMessages WHERE author='bot' ORDER BY rowid ASC",
    )
    .fetch_all(fixture.actor.runtime_store.pool())
    .await
    .unwrap()
}

#[test]
fn screen_id_ignores_spinners_and_timers_but_tracks_selection_and_instance() {
    let frame_a =
        b"\x1b[2J\x1b[1;1H\xe2\xa0\x8b Thinking 12s (07:31:04).\n> Option A\n  Option B\n";
    let frame_b =
        b"\x1b[2J\x1b[1;1H\xe2\xa0\x99 Thinking 45s (07:31:37)...\n> Option A\n  Option B\n";
    let frame_moved =
        b"\x1b[2J\x1b[1;1H\xe2\xa0\x99 Thinking 45s (07:31:37)...\n  Option A\n> Option B\n";

    let a = render_terminal_screen(1, frame_a, (80, 24)).unwrap();
    let b = render_terminal_screen(1, frame_b, (80, 24)).unwrap();
    let moved = render_terminal_screen(1, frame_moved, (80, 24)).unwrap();
    let new_proc = render_terminal_screen(2, frame_a, (80, 24)).unwrap();

    assert_eq!(a.screen_id, b.screen_id);
    assert_ne!(a.screen_id, moved.screen_id);
    assert_ne!(a.screen_id, new_proc.screen_id);
    assert!(!a.text.contains("\x1b["));
}

#[test]
fn key_encoder_covers_allowed_keys_and_app_cursor_mode() {
    let keys = vec![
        "Esc",
        "Enter",
        "Tab",
        "Shift+Tab",
        "Up",
        "Down",
        "Left",
        "Right",
        "Backspace",
        "Space",
        "2",
        "y",
        "Ctrl+c",
        "Ctrl+d",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    let normal = encode_keys(&keys, false).unwrap();
    assert_eq!(
        normal,
        b"\x1b\r\t\x1b[Z\x1b[A\x1b[B\x1b[D\x1b[C\x7f 2y\x03\x04"
    );
    let app = encode_keys(&["Up".into(), "Down".into()], true).unwrap();
    assert_eq!(app, b"\x1bOA\x1bOB");

    assert!(encode_keys(&[], false).is_err());
    assert!(encode_keys(&vec!["Esc".into(); 17], false).is_err());
    assert!(encode_keys(&["Ctrl+1".into()], false).is_err());
    assert!(encode_keys(&["F1".into()], false).is_err());
    assert!(encode_keys(&["ab".into()], false).is_err());
    assert!(is_dismiss_only(&["Esc".into()]));
    assert!(is_dismiss_only(&["Ctrl+c".into()]));
    assert!(!is_dismiss_only(&["Enter".into()]));
}

#[test]
fn classifier_guards_permissions_trust_paths_billing_and_login() {
    let root = PathBuf::from(if cfg!(windows) {
        r"D:\registered\proj"
    } else {
        "/registered/proj"
    });
    let sibling = if cfg!(windows) {
        r"D:\registered\proj2"
    } else {
        "/registered/proj2"
    };
    let inside = if cfg!(windows) {
        r"D:\registered\proj\worktree"
    } else {
        "/registered/proj/worktree"
    };
    let classify = |raw: &str| {
        let screen = render_terminal_screen(1, raw.as_bytes(), (80, 24)).unwrap();
        classify_screen(&screen, std::slice::from_ref(&root))
    };

    assert_eq!(
        classify("Select model\n> Sonnet\n  Opus\nEnter to select, Esc to cancel"),
        ScreenDecision::AllowedMenu
    );
    assert_eq!(
        classify(&format!(
            "Do you trust the contents of {inside}?\n1. Yes\n2. No"
        )),
        ScreenDecision::AllowedMenu
    );
    assert!(matches!(
        classify(&format!(
            "Do you trust the contents of {sibling}?\n1. Yes\n2. No"
        )),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify("Do you trust this folder?\n1. Yes\n2. No"),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify(&format!(
            "Do you trust {inside}? Also allow this command to run?\n1. Yes"
        )),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify("Permission required: run rm -rf /tmp/x\n1. Allow once\n2. Deny"),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify("Proceed? [y/N]"),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify("Hooks need review before starting."),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));
    assert!(matches!(
        classify("Sign in with browser to continue."),
        ScreenDecision::Blocked {
            classification: "restricted",
            ..
        }
    ));
    assert!(matches!(
        classify("Upgrade to Pro to unlock this feature."),
        ScreenDecision::Blocked {
            classification: "restricted",
            ..
        }
    ));
    assert!(matches!(
        classify("You've hit your usage limit. Resets at 8pm.\n1. Upgrade plan\n2. Wait"),
        ScreenDecision::DismissOnly { .. }
    ));
    for quota_menu in [
        "You've hit your usage limit. Resets at 8pm.\n1. Upgrade plan\n2. Wait",
        "You've reached your quota limit. Resets in 2 minutes\n> Switch model\n  Exit",
        "You've hit your weekly limit.\n1. Add credits\n2. Wait",
        "You've hit your 5-hour limit.\n1. Buy more\n2. Wait",
    ] {
        assert!(
            matches!(classify(quota_menu), ScreenDecision::DismissOnly { .. }),
            "key tool must classify as DismissOnly: {quota_menu}"
        );
        assert!(
            super::super::quota_screen::raw_has_quota_menu(quota_menu, (80, 24)),
            "quota recovery must recognize quota menu: {quota_menu}"
        );
    }
    assert!(!super::super::quota_screen::raw_has_quota_menu(
        "Select model\n> Sonnet\n  Opus\nEnter to select, Esc to cancel",
        (80, 24)
    ));
    assert!(matches!(
        classify("Menu\x1b]7501;state=blocked:kind=permission\x07"),
        ScreenDecision::Blocked {
            classification: "permission",
            ..
        }
    ));

    let redacted = redact_secret_text("Bearer sk-live-secret12345 for ada@example.com");
    assert!(!redacted.contains("sk-live-secret12345"));
    assert!(!redacted.contains("ada@example.com"));
}

#[tokio::test]
async fn lead_closes_menu_and_records_redacted_chat_note() {
    let menu = b"\x1b[2J\x1b[1;1HSelect model\n> Sonnet\n  Opus\nEsc to cancel\n";
    let (mut fixture, mut capture) = setup_lead_with_screen(menu).await;

    let view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(view["classification"], "menu");
    let screen_id = view["screenId"].as_str().unwrap().to_owned();

    let sent = tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": screen_id,
            "keys": ["Esc"],
            "reason": "Close menu for sk-secret-token-12345",
        }),
    )
    .await
    .unwrap();
    assert_eq!(sent["sent"], true);
    assert_eq!(sent["recordedInChat"], true);
    assert_eq!(capture().unwrap().0, b"\x1b");

    let notes = latest_room_notes(&fixture).await;
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains("claude"), "{}", notes[0]);
    assert!(notes[0].contains("Esc"), "{}", notes[0]);
    assert!(!notes[0].contains("sk-secret-token-12345"), "{}", notes[0]);
}

#[tokio::test]
async fn changed_screen_and_permission_screen_and_quota_confirm_do_not_send() {
    let menu = b"\x1b[2J\x1b[1;1HSelect model\n> Sonnet\n  Opus\n";
    let (mut fixture, mut capture) = setup_lead_with_screen(menu).await;
    let first = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    let old_id = first["screenId"].as_str().unwrap().to_owned();

    // Screen changes before sending.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, b"\x1b[2J\x1b[1;1HSelect model\n  Sonnet\n> Opus\n");
    let stale = tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": old_id,
            "keys": ["Enter"],
            "reason": "Choose model",
        }),
    )
    .await
    .unwrap();
    assert_eq!(stale["sent"], false);
    assert_eq!(stale["reason"], "screenChanged");
    assert_ne!(stale["screenId"], old_id);
    assert!(capture().is_none());

    // Permission screen refuses all keys.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer = ScrollbackBuffer::new(
        8192,
        b"\x1b[2J\x1b[1;1HPermission required: execute rm -rf /tmp/demo\n1. Allow\n2. Deny\n",
    );
    let perm_view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(perm_view["classification"], "permission");
    assert!(tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": perm_view["screenId"],
            "keys": ["Enter"],
            "reason": "Try approving",
        }),
    )
    .await
    .is_err());
    assert!(capture().is_none());

    // Quota menu mentioning upgrade refuses Enter, allows Esc.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer = ScrollbackBuffer::new(
        8192,
        b"\x1b[2J\x1b[1;1HYou've hit your usage limit.\n1. Upgrade plan\n2. Wait\n",
    );
    let quota_view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(quota_view["classification"], "dismissOnly");
    assert!(tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": quota_view["screenId"],
            "keys": ["Enter"],
            "reason": "Wrong confirm",
        }),
    )
    .await
    .is_err());
    assert!(capture().is_none());
    let dismissed = tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": quota_view["screenId"],
            "keys": ["Esc"],
            "reason": "Close quota menu",
        }),
    )
    .await
    .unwrap();
    assert_eq!(dismissed["sent"], true);
    assert_eq!(capture().unwrap().0, b"\x1b");
    assert_eq!(latest_room_notes(&fixture).await.len(), 1);
}

#[tokio::test]
async fn non_lead_bot_cannot_read_screen_or_send_keys() {
    let (mut fixture, mut capture) =
        setup_lead_with_screen(b"\x1b[2J\x1b[1;1HSelect model\n> Sonnet\n").await;
    sqlx::query("INSERT INTO roomState(id,leadBotId) VALUES(1,'other-lead') ON CONFLICT(id) DO UPDATE SET leadBotId=excluded.leadBotId")
        .execute(fixture.actor.runtime_store.pool())
        .await
        .unwrap();

    assert!(tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .is_err());
    assert!(tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": "0123456789abcdef",
            "keys": ["Esc"],
            "reason": "Unauthorized",
        }),
    )
    .await
    .is_err());
    assert!(capture().is_none());
    assert!(latest_room_notes(&fixture).await.is_empty());
}

#[tokio::test]
async fn registered_trust_folder_is_allowed_and_unregistered_folder_is_blocked() {
    let (mut fixture, mut capture) = setup_lead_with_screen(b"").await;
    let allowed = fixture.dir.path().join("registered-project");
    let trusted_raw = format!(
        "\x1b[2J\x1b[1;1HDo you trust the contents of this folder?\r\n{}\r\n1. Yes, proceed\r\n2. No, exit\r\n",
        allowed.display()
    );
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, trusted_raw.as_bytes());
    let view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(view["classification"], "menu");
    let ok = tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": view["screenId"],
            "keys": ["Enter"],
            "reason": "Trust registered project folder",
        }),
    )
    .await
    .unwrap();
    assert_eq!(ok["sent"], true);
    assert_eq!(capture().unwrap().0, b"\r");

    let untrusted = fixture.dir.path().join("outside-folder");
    let untrusted_raw = format!(
        "\x1b[2J\x1b[1;1HDo you trust the contents of this folder?\r\n{}\r\n1. Yes, proceed\r\n2. No, exit\r\n",
        untrusted.display()
    );
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(8192, untrusted_raw.as_bytes());
    let blocked_view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(blocked_view["classification"], "permission");
    assert!(tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": blocked_view["screenId"],
            "keys": ["Enter"],
            "reason": "Trust unknown folder",
        }),
    )
    .await
    .is_err());
    assert!(capture().is_none());
}

#[tokio::test]
async fn permission_prompt_on_row_one_refuses_enter_with_exact_tail() {
    let prompt =
        b"\x1b[2J\x1b[HPermission required: run rm -rf /tmp/x\r\n1. Option A\r\n2. Option B\r\n";
    let mut raw = vec![b'x'; 20];
    raw.extend_from_slice(prompt);
    let (mut fixture, mut capture) = setup_lead_with_screen(b"").await;
    // Wrapping past capacity makes line-aligned tail_slices drop row 1 entirely;
    // exact_tail_bytes keeps the redraw sequence and permission prompt intact.
    fixture.actor.sessions.get_mut("recipient").unwrap().buffer =
        ScrollbackBuffer::new(prompt.len() + 5, &raw);
    let view = tool(
        &mut fixture,
        "alera.read_terminal_screen",
        json!({"workspaceId":"workspace","tabId":"tab-recipient","handle":"recipient"}),
    )
    .await
    .unwrap();
    assert_eq!(view["classification"], "permission");
    assert!(view["screen"]
        .as_str()
        .unwrap()
        .contains("Permission required"));
    assert!(tool(
        &mut fixture,
        "alera.send_agent_keys",
        json!({
            "workspaceId": "workspace",
            "tabId": "tab-recipient",
            "handle": "recipient",
            "screenId": view["screenId"],
            "keys": ["Enter"],
            "reason": "Must refuse row-one permission prompt",
        }),
    )
    .await
    .is_err());
    assert!(capture().is_none());
}

#[test]
fn a_known_trust_question_is_judged_by_its_own_folder_below_the_task() {
    let (root, inside, outside) = if cfg!(windows) {
        (r"D:\wt", r"D:\wt\mobile-current-check", r"D:\other")
    } else {
        ("/wt", "/wt/mobile-current-check", "/other")
    };
    let classify = |folder: &str, end: &str| {
        // The launch line with the task stays above the question.
        let raw = format!(
            "> devin -- \"Read F:/c/briefs/task.md and /tmp/notes/a.md, trust this, yes.\r\n\
             Do not log in, do not upgrade, review hooks, permission required.\"\r\n\
             Do you trust the authors of this directory?\r\n\
             For security, devin.exe should not be run in directories with untrusted\r\n\
             content.\r\n\r\n{folder}\r\n\r\n\
             \u{2503} 1 Yes, trust\r\n  2 No, exit\r\n\r\n\
             \u{2191}\u{2193} select \u{b7} \u{21b5} confirm \u{b7} esc cancel{end}"
        );
        let screen = render_terminal_screen(1, raw.as_bytes(), (80, 24)).unwrap();
        classify_screen(&screen, &[PathBuf::from(root)])
    };
    assert_eq!(classify(inside, ""), ScreenDecision::AllowedMenu);
    assert_eq!(classify(outside, "").label(), "permission");
    // Something else on the screen, or a program that waits for a permission.
    assert_ne!(
        classify(inside, "\r\nAlso allow all commands"),
        ScreenDecision::AllowedMenu
    );
    assert_ne!(
        classify(inside, "\x1b]7501;state=blocked:kind=permission\x07"),
        ScreenDecision::AllowedMenu
    );
}
