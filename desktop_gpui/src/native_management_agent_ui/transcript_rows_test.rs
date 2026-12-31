use super::*;

fn message(key: &str, kind: &'static str, text: &str) -> ManagementMessage {
    ManagementMessage {
        key: format!("g:{key}"),
        kind,
        text: text.into(),
        ..Default::default()
    }
}
fn tool(key: &str) -> ManagementMessage {
    let mut row = message(key, "Tool", key);
    row.tool = Some(management_center::ManagementToolCall {
        key: row.key.clone(),
        statuses: vec!["completed".into()],
        ..Default::default()
    });
    row
}
fn edit(key: &str, path: &str) -> ManagementMessage {
    let mut row = tool(key);
    row.tool.as_mut().unwrap().files = vec![management_center::ManagementFileChange {
        path: path.into(),
        added: 1,
        removed: 0,
    }];
    row
}
fn end(key: &str, reason: &str, elapsed_ms: Option<u64>) -> ManagementMessage {
    let mut row = message(key, "Status", &format!("Turn: {reason}"));
    row.elapsed_ms = elapsed_ms;
    row
}
fn shape(rows: &[TranscriptRow]) -> Vec<(RowKind, std::ops::Range<usize>)> {
    rows.iter()
        .map(|row| (row.kind, row.range.clone()))
        .collect()
}
const M: RowKind = RowKind::Message;
const T: RowKind = RowKind::Tools;
const H: RowKind = RowKind::Thought;
const LIVE: RowKind = RowKind::Turn {
    state: TurnState::Running,
    elapsed_ms: None,
    open: None,
};
fn bar(state: TurnState, elapsed_ms: Option<u64>, open: Option<bool>) -> RowKind {
    RowKind::Turn {
        state,
        elapsed_ms,
        open,
    }
}

#[test]
fn management_bot_chat_folds_every_settled_turn_to_its_last_words() {
    let mut messages = vec![
        message("1", "You", "fix it"),
        message("2", "Agent", "Looking."),
        tool("3"),
        message("4", "Status", "Management action: applied"),
        message("5", "Agent", "Done."),
        edit("6", "a.rs"),
    ];
    let running = transcript_rows(&messages, true, &|_| false, &|_| false);
    assert_eq!(
        shape(&running),
        [
            (M, 0..1),
            (LIVE, 1..1),
            (M, 1..2),
            (T, 2..3),
            (M, 3..4),
            (M, 4..5),
            (T, 5..6)
        ]
    );
    assert!(running[6].live && !running[3].live);
    assert!(running.iter().all(|row| !row.ends_answer));
    for (reason, state) in [
        ("end_turn", TurnState::Done),
        ("cancelled", TurnState::Interrupted),
        ("refusal", TurnState::Failed),
        ("max_tokens", TurnState::Failed),
    ] {
        messages.truncate(6);
        messages.push(end("7", reason, Some(32_000)));
        let rows = transcript_rows(&messages, false, &|_| false, &|_| false);
        // Work before and after the answer folds, the note stays.
        let mut expected = vec![
            (M, 0..1),
            (bar(state, Some(32_000), Some(false)), 1..6),
            (M, 3..4),
            (M, 4..5),
            (RowKind::Changes, 1..6),
        ];
        if state == TurnState::Failed {
            expected.push((M, 6..7));
        }
        assert_eq!(shape(&rows), expected, "{reason}");
        assert!(rows[3].ends_answer && !rows[2].ends_answer);
        assert!(rows.iter().all(|row| !row.covers(1) && !row.covers(5)));
        let open = transcript_rows(&messages, false, &|key| key == "turn:g:7", &|_| false);
        assert_eq!(
            shape(&open)[2..7],
            [(M, 1..2), (T, 2..3), (M, 3..4), (M, 4..5), (T, 5..6)],
            "{reason} opens in the original order"
        );
        assert!(open[5].ends_answer);
    }
}

#[test]
fn management_bot_chat_turns_without_words_fold_wholly() {
    let mut messages = vec![
        message("1", "You", "go"),
        tool("2"),
        end("3", "end_turn", None),
        message("4", "You", "again"),
        message("5", "Agent", "Hi."),
        end("6", "end_turn", None),
        message("7", "You", "stop"),
        end("8", "cancelled", None),
        message("9", "You", "no"),
    ];
    let mut rejected = message("10", "Status", "Prompt rejected");
    rejected.elapsed_ms = None;
    messages.push(rejected);
    assert_eq!(
        shape(&transcript_rows(&messages, false, &|_| false, &|_| false)),
        [
            (M, 0..1),
            (bar(TurnState::Done, None, Some(false)), 1..2),
            // Nothing is hidden and nothing is known, so no bar.
            (M, 3..4),
            (M, 4..5),
            (M, 6..7),
            (bar(TurnState::Interrupted, None, None), 7..7),
            (M, 8..9),
            (M, 9..10),
        ]
    );
    assert!(transcript_rows(&[], true, &|_| false, &|_| false).is_empty());
}

#[test]
fn management_bot_chat_thoughts_join_the_calls_around_them() {
    let mut messages = vec![
        message("1", "You", "go"),
        message("2", "Thought", "a"),
        message("3", "Thought", "b"),
        tool("4"),
        message("5", "Thought", "c"),
        tool("6"),
        message("7", "Thought", "d"),
    ];
    let rows = transcript_rows(&messages, true, &|_| false, &|_| false);
    // The last thought belongs to the activity line.
    assert_eq!(
        shape(&rows),
        [(M, 0..1), (LIVE, 1..1), (H, 1..3), (T, 3..6)]
    );
    assert!(rows[3].live);
    assert_eq!(live_thoughts(&messages), 6);
    assert_eq!(
        shape(&transcript_rows(&messages, false, &|_| false, &|_| false)),
        [(M, 0..1), (H, 1..3), (T, 3..6), (H, 6..7)]
    );
    messages.push(message("8", "Agent", "Done."));
    let rows = transcript_rows(&messages, true, &|_| false, &|_| false);
    assert_eq!(rows[4].kind, H);
    assert_eq!(live_thoughts(&messages), messages.len());
}

#[test]
fn management_bot_chat_steps_sit_closer_than_messages() {
    let messages = vec![
        message("1", "You", "go"),
        message("2", "Agent", "Looking."),
        tool("3"),
        message("4", "Agent", "Done."),
        end("5", "end_turn", Some(1000)),
        message("6", "You", "more"),
        message("7", "Agent", "Yes."),
    ];
    let gaps = |open: bool| {
        transcript_rows(&messages, true, &|_| open, &|_| false)
            .iter()
            .map(|row| row.gap)
            .collect::<Vec<_>>()
    };
    assert_eq!(gaps(false), [8., 16., 16., 8., 8., 16.]);
    assert_eq!(gaps(true), [8., 8., 8., 8., 16., 8., 8., 16.]);
}

#[test]
fn management_bot_chat_tool_runs_are_bounded_and_keep_generations_apart() {
    let mut messages = (0..30).map(|i| tool(&i.to_string())).collect::<Vec<_>>();
    messages.push(tool("x"));
    messages[30].tool.as_mut().unwrap().key = "other:1".into();
    let lengths = transcript_rows(&messages, false, &|_| false, &|_| false)
        .iter()
        .map(|row| row.range.len())
        .collect::<Vec<_>>();
    assert_eq!(lengths, [24, 6, 1]);
}

#[test]
fn management_bot_chat_durations_and_turn_labels() {
    assert_eq!(duration_text(900), "0s");
    assert_eq!(duration_text(12_400), "12s");
    assert_eq!(duration_text(65_000), "1m 5s");
    assert_eq!(duration_text(3_723_000), "1h 2m 3s");
    let say = |state, ms| turn_label(UiLocale::English, state, ms);
    assert_eq!(say(TurnState::Running, Some(12_000)), "Working for 12s");
    assert_eq!(say(TurnState::Done, None), "Show work");
    assert_eq!(
        say(TurnState::Interrupted, Some(1000)),
        "Interrupted after 1s"
    );
    assert_eq!(say(TurnState::Failed, Some(1000)), "Failed after 1s");
}

fn action(key: &str, id: &str) -> ManagementMessage {
    let mut row = message(key, "Status", "Management action: executed");
    row.action_id = Some(id.into());
    row
}

#[test]
fn management_bot_chat_shows_the_workers_of_a_turn_once_below_its_answer() {
    let messages = vec![
        message("1", "You", "ask two agents"),
        action("2", "a"),
        tool("3"),
        action("4", "b"),
        message("5", "Agent", "Both started."),
        end("6", "end_turn", None),
    ];
    let known = |id: &str| matches!(id, "a" | "b");
    let rows = transcript_rows(&messages, false, &|_| false, &known);
    assert_eq!(
        shape(&rows),
        [
            (M, 0..1),
            (bar(TurnState::Done, None, Some(false)), 1..5),
            (M, 4..5),
            (RowKind::Workers, 1..5),
        ]
    );
    assert_eq!(rows[3].key, "workers:g:2");
    assert!(!rows[3].covers(1), "a card is not the text of its line");
    let open = transcript_rows(&messages, false, &|_| true, &known);
    assert_eq!(
        shape(&open)[2..],
        [(T, 2..3), (M, 4..5), (RowKind::Workers, 1..5)]
    );
    // Without a card the line of the action stays.
    let plain = transcript_rows(&messages, false, &|_| false, &|_| false);
    assert_eq!(plain.iter().filter(|row| row.kind == M).count(), 4);
}

#[test]
fn management_bot_chat_starts_a_turn_with_a_notice_about_workers() {
    let messages = vec![
        message("1", "You", "ask an agent"),
        action("2", "a"),
        message("3", "Notice", "a reported"),
        message("4", "Agent", "It is done."),
        end("5", "end_turn", None),
    ];
    let rows = transcript_rows(&messages, false, &|_| false, &|id| id == "a");
    assert_eq!(
        shape(&rows),
        [(M, 0..1), (RowKind::Workers, 1..2), (M, 2..3), (M, 3..4)]
    );
    let live = transcript_rows(&messages[..3], true, &|_| false, &|_| false);
    assert_eq!(live.last().unwrap().kind, LIVE);
}

#[test]
fn quiet_reminders_share_one_line_until_it_is_opened() {
    use alera_gpui_desktop::management_reminder::Reminder;
    let notice = |key: &str| {
        let mut row = message(key, "Notice", "[Alera] Automatic check");
        row.reminder = Reminder::read(&serde_json::Value::Null, &row.text);
        row
    };
    let messages = [
        notice("1"),
        message("2", "Agent", "ALERA_OK"),
        end("3", "end_turn", Some(15_000)),
        notice("4"),
        message("5", "Agent", "ALERA_OK"),
        end("6", "end_turn", None),
    ];
    let rows = transcript_rows(&messages, false, &|_| false, &|_| false);
    assert_eq!(
        shape(&rows),
        [(RowKind::Routines { count: 2, open: false }, 0..6)]
    );
    let open = |key: &str| key == "group:routine:g:1" || key == "routine:g:1";
    let rows = transcript_rows(&messages, false, &open, &|_| false);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2].kind, RowKind::Reminder);
}

#[test]
fn a_quiet_report_is_only_seen_and_a_quiet_reminder_has_nothing() {
    use super::super::reminder_lines::quiet_note;
    use alera_gpui_desktop::management_reminder::Reminder;

    let of = |kind: &str| {
        Reminder::read(&serde_json::json!({"items":[{"kind":kind}]}), "").expect("known kind")
    };
    assert_eq!(quiet_note(Some(&of("report"))), "Seen by the lead");
    assert_eq!(quiet_note(Some(&of("reply"))), "Seen by the lead");
    assert_eq!(quiet_note(Some(&of("timer"))), "Nothing to report");
    assert_eq!(quiet_note(None), "Nothing to report");
}
