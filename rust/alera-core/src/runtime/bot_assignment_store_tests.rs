#![cfg(test)]

use super::*;
use chrono::{DateTime, Duration, Utc};
use BotAssignmentEvent as Event;
use BotAssignmentState as State;

pub(super) fn id(n: u32) -> String {
    format!("{n:08}-0000-4000-8000-000000000001")
}

pub(super) fn start() -> DateTime<Utc> {
    "2026-12-25T00:00:00Z".parse().unwrap()
}

pub(super) async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open_for_test(dir.path()).await.unwrap();
    store
        .edit_management_bots(None, |all| {
            all.bots = [1, 2]
                .map(|n| ManagementBot {
                    id: id(n),
                    name: format!("Bot {n}"),
                    session_ids: vec![id(10 + n)],
                    ..Default::default()
                })
                .to_vec();
            Ok(())
        })
        .await
        .unwrap();
    (dir, store)
}

pub(super) fn new(bot: u32, n: u32) -> NewBotAssignment {
    NewBotAssignment {
        id: id(1000 + n),
        bot_id: id(bot),
        chat_id: id(10 + bot),
        title: None,
        task: "\n  Fix the sidebar order\nand test it".into(),
        project_id: "project".into(),
        workspace_id: format!("workspace-{n}"),
        workspace_instance_id: format!("instance-{n}"),
        workspace_name: format!("Workspace {n}"),
        profile_id: "profile".into(),
        profile_name: "Codex".into(),
        agent_type: "codex".into(),
    }
}

fn error() -> String {
    "it broke".into()
}

/// The event an assignment in `from` receives to end up in `to`.
fn event(from: State, to: State) -> Event {
    match to {
        State::Running if from == State::Preparing => Event::Started {
            tab_id: "tab".into(),
            session_id: "session".into(),
            session_instance: 7,
        },
        State::Preparing => unreachable!("nothing returns to preparing"),
        State::Running => Event::Resumed,
        State::NeedsInput => Event::NeedsInput,
        State::Reported => Event::Reported {
            report: Some("Done".into()),
        },
        State::Accepted => Event::Accepted {
            by: BotAssignmentAccepter::Bot,
            evidence: "Tests pass".into(),
        },
        State::Failed => Event::Failed { error: error() },
        State::Stopped => Event::Stopped,
        State::Lost => Event::Lost { error: error() },
        State::Uncertain => Event::Uncertain { error: error() },
    }
}

/// Creates an assignment and moves it along `path`.
pub(super) async fn reach(store: &RuntimeStore, bot: u32, n: u32, path: &[State]) -> BotAssignment {
    let mut item = store
        .create_bot_assignment(new(bot, n), start())
        .await
        .unwrap();
    for to in path {
        let step = event(item.state, *to);
        let (next, changed) = store
            .advance_bot_assignment(&item.id, step, start())
            .await
            .unwrap();
        assert!(changed);
        item = next;
    }
    item
}

#[tokio::test]
async fn only_the_listed_transitions_are_possible() {
    use State::*;
    let states = [
        (Preparing, vec![], vec![Running, Failed, Stopped, Uncertain]),
        (
            Running,
            vec![Running],
            vec![NeedsInput, Reported, Stopped, Lost],
        ),
        (
            NeedsInput,
            vec![Running, NeedsInput],
            vec![Running, Reported, Stopped, Lost],
        ),
        (
            Reported,
            vec![Running, Reported],
            vec![Running, Accepted, Stopped],
        ),
        (Accepted, vec![Running, Reported, Accepted], vec![]),
        (Failed, vec![Failed], vec![]),
        (Stopped, vec![Stopped], vec![Running]),
        (Lost, vec![Running, Lost], vec![]),
        (Uncertain, vec![Uncertain], vec![Stopped]),
    ];
    let all: Vec<State> = states.iter().map(|(state, _, _)| *state).collect();
    let (_dir, store) = store().await;
    let mut n = 0;
    for (from, path, allowed) in &states {
        for to in all.iter().filter(|to| **to != Preparing) {
            // Each pair starts from a Bot without limits or other work.
            sqlx::query("DELETE FROM botAssignments")
                .execute(store.pool())
                .await
                .unwrap();
            store.resume_bot_dispatch(&id(1), start()).await.unwrap();
            n += 1;
            let before = reach(&store, 1, n, path).await;
            assert_eq!(before.state, *from);
            let result = store
                .advance_bot_assignment(&before.id, event(*from, *to), start())
                .await;
            let after = store.bot_assignment(&before.id).await.unwrap().unwrap();
            if from == to {
                assert!(!result.unwrap().1, "{from:?} was repeated");
                assert_eq!(after, before);
            } else if allowed.contains(to) {
                assert_eq!(result.unwrap(), (after.clone(), true));
                assert_eq!(after.state, *to);
                assert_eq!(
                    after.ended_at.is_some(),
                    matches!(to, Accepted | Failed | Stopped | Lost)
                );
            } else {
                assert!(result.is_err(), "{from:?} became {to:?}");
                assert_eq!(after, before);
            }
        }
    }
}

#[tokio::test]
async fn a_worker_starts_only_with_its_identity() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[]).await;
    assert_eq!(item.title, "Fix the sidebar order");
    let resumed = store.advance_bot_assignment(&item.id, Event::Resumed, start());
    assert!(resumed.await.is_err());
    let running = event(State::Preparing, State::Running);
    let (item, _) = store
        .advance_bot_assignment(&item.id, running.clone(), start())
        .await
        .unwrap();
    assert_eq!(item.session_instance, Some(7));
    store
        .advance_bot_assignment(&item.id, Event::Stopped, start())
        .await
        .unwrap();
    // A stopped worker continues; it is not a new one.
    let restarted = store.advance_bot_assignment(&item.id, running, start());
    assert!(restarted.await.is_err());
}

#[tokio::test]
async fn each_turn_wakes_the_bot_once_per_cause() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    let repeated = event(State::Running, State::Reported);
    let (same, changed) = store
        .advance_bot_assignment(&item.id, repeated.clone(), start())
        .await
        .unwrap();
    assert!(!changed && same.turn_sequence == 1);
    // The worker asks twice in its second turn, then reports.
    for step in [
        Event::Resumed,
        Event::NeedsInput,
        Event::Resumed,
        Event::NeedsInput,
        repeated,
        Event::Accepted {
            by: BotAssignmentAccepter::User,
            evidence: " I looked at it ".into(),
        },
    ] {
        store
            .advance_bot_assignment(&item.id, step, start())
            .await
            .unwrap();
    }
    let wakes = store.queued_bot_wakes().await.unwrap();
    let causes: Vec<_> = wakes.iter().map(|w| (w.cause, w.turn_sequence)).collect();
    assert_eq!(
        causes,
        [
            (BotWakeCause::Reported, 1),
            (BotWakeCause::NeedsInput, 1),
            (BotWakeCause::Reported, 2),
        ]
    );
    assert!(wakes.iter().all(|wake| wake.chat_id == id(11)));
    let item = store.bot_assignment(&item.id).await.unwrap().unwrap();
    assert_eq!(item.accepted_evidence.as_deref(), Some("I looked at it"));
    assert_eq!(item.accepted_by, Some(BotAssignmentAccepter::User));
    let day = start() - Duration::days(1);
    assert_eq!(store.bot_wake_batches_since(&id(1), day).await.unwrap(), 0);
}

#[tokio::test]
async fn a_state_never_changes_without_its_wake() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    sqlx::query(
        "CREATE TRIGGER refuse BEFORE INSERT ON botWakes BEGIN SELECT RAISE(ABORT,'full'); END",
    )
    .execute(store.pool())
    .await
    .unwrap();
    let report = event(State::Running, State::Reported);
    let result = store.advance_bot_assignment(&item.id, report, start());
    assert!(result.await.is_err());
    assert_eq!(store.bot_assignment(&item.id).await.unwrap(), Some(item));
}

#[tokio::test]
async fn two_approvals_cannot_both_take_the_last_slot() {
    let (dir, store) = store().await;
    // A second store has its own connections, like two concurrent requests.
    let other = RuntimeStore::open(dir.path()).await.unwrap();
    store.set_bot_worker_limit(Some(2)).await.unwrap();
    reach(&store, 1, 1, &[State::Running]).await;
    let (a, b) = tokio::join!(
        store.create_bot_assignment(new(1, 2), start()),
        other.create_bot_assignment(new(1, 3), start()),
    );
    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(), 1);
    let refused = a.err().or(b.err()).unwrap();
    assert_eq!(refused.to_string(), BOT_ASSIGNMENT_LIMIT);
    // Another Bot has its own slots, but no one shares a busy worktree.
    let mut same = new(2, 4);
    same.workspace_id = "workspace-1".into();
    let shared = store.create_bot_assignment(same, start()).await;
    assert_eq!(shared.unwrap_err().to_string(), BOT_WORKTREE_BUSY);
    // A reported worker frees its slot and its worktree.
    let report = event(State::Running, State::Reported);
    store
        .advance_bot_assignment(&id(1001), report, start())
        .await
        .unwrap();
    let mut again = new(1, 5);
    again.workspace_id = "workspace-1".into();
    store.create_bot_assignment(again, start()).await.unwrap();
    assert_eq!(store.bot_assignments(&id(1)).await.unwrap().len(), 3);
}

#[tokio::test]
async fn the_user_chooses_how_many_workers_a_bot_has() {
    let (_dir, store) = store().await;
    let mut next = 1;
    for limit in [None, Some(2), Some(4), Some(6), Some(8)] {
        // Four without a choice of the user.
        if let Some(limit) = limit {
            store.set_bot_worker_limit(Some(limit)).await.unwrap();
        }
        let limit = limit.or(BOT_WORKER_LIMIT);
        assert_eq!(store.bot_worker_limit().await.unwrap(), limit);
        while i64::from(next) <= limit.unwrap() {
            store.create_bot_assignment(new(1, next), start()).await.unwrap();
            next += 1;
        }
        let refused = store.create_bot_assignment(new(1, 90), start()).await;
        assert_eq!(refused.unwrap_err().to_string(), BOT_ASSIGNMENT_LIMIT);
    }
    for wrong in [0, 1, 3, 10, -2] {
        assert!(store.set_bot_worker_limit(Some(wrong)).await.is_err());
    }
    store.set_bot_worker_limit(None).await.unwrap();
    assert_eq!(store.bot_worker_limit().await.unwrap(), None);
    store.create_bot_assignment(new(1, 90), start()).await.unwrap();
    // The other rules stay without a limit.
    let mut same = new(1, 91);
    same.workspace_id = "workspace-90".into();
    let shared = store.create_bot_assignment(same, start()).await;
    assert_eq!(shared.unwrap_err().to_string(), BOT_WORKTREE_BUSY);
}

#[tokio::test]
async fn an_assignment_needs_its_bot_a_task_and_a_new_id() {
    let (_dir, store) = store().await;
    let mut foreign = new(1, 1);
    foreign.chat_id = id(12);
    assert!(store.create_bot_assignment(foreign, start()).await.is_err());
    let mut empty = new(1, 1);
    empty.task = " \n ".into();
    assert!(store.create_bot_assignment(empty, start()).await.is_err());
    reach(&store, 1, 1, &[State::Failed]).await;
    let repeated = store.create_bot_assignment(new(1, 1), start()).await;
    assert!(repeated.is_err());
}

#[tokio::test]
async fn three_failures_in_a_row_pause_the_bot_until_it_is_resumed() {
    let (_dir, store) = store().await;
    reach(&store, 1, 1, &[State::Failed]).await;
    reach(&store, 1, 2, &[State::Running, State::Lost]).await;
    reach(
        &store,
        1,
        3,
        &[State::Running, State::Reported, State::Accepted],
    )
    .await;
    for n in 4..=6 {
        let state = store.bot_dispatch_state(&id(1)).await.unwrap();
        assert_eq!(state.paused_reason, None);
        reach(&store, 1, n, &[State::Failed]).await;
    }
    let state = store.bot_dispatch_state(&id(1)).await.unwrap();
    assert_eq!(state.consecutive_failures, MAX_BOT_FAILURES_IN_A_ROW);
    assert!(state.paused_reason.is_some());
    let refused = store.create_bot_assignment(new(1, 7), start()).await;
    assert_eq!(refused.unwrap_err().to_string(), BOT_WORK_PAUSED);
    reach(&store, 2, 8, &[]).await;
    store.resume_bot_dispatch(&id(1), start()).await.unwrap();
    reach(&store, 1, 9, &[]).await;
}

#[tokio::test]
async fn a_long_report_keeps_its_start_and_end() {
    let (_dir, store) = store().await;
    let item = reach(&store, 1, 1, &[State::Running]).await;
    let report = format!("start{}end", "\u{4e2d}".repeat(3000));
    let (item, _) = store
        .advance_bot_assignment(
            &item.id,
            Event::Reported {
                report: Some(report),
            },
            start(),
        )
        .await
        .unwrap();
    let kept = item.report.unwrap();
    assert!(item.report_truncated && kept.len() <= 4096);
    assert!(kept.starts_with("start") && kept.ends_with("end"));
    // A worker that says nothing has still reported.
    let quiet = reach(&store, 1, 2, &[State::Running]).await;
    let nothing = Event::Reported { report: None };
    let (quiet, _) = store
        .advance_bot_assignment(&quiet.id, nothing, start())
        .await
        .unwrap();
    assert_eq!((quiet.state, quiet.report), (State::Reported, None));
}

#[tokio::test]
async fn cleanup_keeps_open_work_and_unsent_wakes() {
    let (_dir, store) = store().await;
    let old = start() - Duration::days(91);
    // Preparing, done, and done with a wake that was never sent.
    for n in 1..=3 {
        reach(&store, 1, n, &[]).await;
        if n > 1 {
            store
                .advance_bot_assignment(&id(1000 + n), event(State::Preparing, State::Failed), old)
                .await
                .unwrap();
        }
    }
    sqlx::query("UPDATE botAssignments SET updatedAt='2026-01-01T00:00:00.000Z'")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE botWakes SET state='delivered' WHERE assignmentId=?")
        .bind(id(1002))
        .execute(store.pool())
        .await
        .unwrap();
    reach(&store, 1, 4, &[State::Stopped]).await;
    let ids = |all: Vec<BotAssignment>| {
        let mut ids: Vec<_> = all.into_iter().map(|item| item.id).collect();
        ids.sort();
        ids
    };
    let left = ids(store.bot_assignments(&id(1)).await.unwrap());
    assert_eq!(left, [id(1001), id(1003), id(1004)]);
    // The number is limited as well, oldest first.
    for n in 0..500 {
        sqlx::query("INSERT INTO botAssignments(id,botId,chatId,title,task,projectId,workspaceId,workspaceInstanceId,workspaceName,profileId,profileName,agentType,tabId,sessionId,sessionInstance,conversationId,state,waitingSince,turnSequence,report,reportTruncated,reportedAt,acceptedBy,acceptedEvidence,lastError,createdAt,updatedAt,endedAt,background,backgroundUntil,untold,workerBotId,originBotId,rootId,parentId,depth,originHostId,hostId,userNamed,workType) SELECT ?,botId,chatId,title,task,projectId,?,workspaceInstanceId,workspaceName,profileId,profileName,agentType,tabId,sessionId,sessionInstance,conversationId,state,waitingSince,turnSequence,report,reportTruncated,reportedAt,acceptedBy,acceptedEvidence,lastError,createdAt,?,endedAt,background,backgroundUntil,untold,workerBotId,originBotId,rootId,parentId,depth,originHostId,hostId,userNamed,workType FROM botAssignments WHERE id=?")
            .bind(id(5000 + n)).bind(format!("copy-{n}"))
            .bind(format_timestamp(start() + Duration::seconds(i64::from(n) + 1)))
            .bind(id(1004))
            .execute(store.pool()).await.unwrap();
    }
    reach(&store, 1, 5, &[]).await;
    let left = ids(store.bot_assignments(&id(1)).await.unwrap());
    assert_eq!(left.len(), 500);
    assert!([1001, 1003, 1005, 5499]
        .iter()
        .all(|n| left.contains(&id(*n))));
    assert!(![1004, 5000].iter().any(|n| left.contains(&id(*n))));
}

#[tokio::test]
async fn deleting_a_bot_removes_its_work_only() {
    let (_dir, store) = store().await;
    reach(&store, 1, 1, &[State::Failed]).await;
    reach(&store, 2, 2, &[State::Failed]).await;
    store
        .edit_management_bots(None, |all| {
            all.bots.retain(|bot| bot.id != id(1));
            Ok(())
        })
        .await
        .unwrap();
    assert!(store.bot_assignments(&id(1)).await.unwrap().is_empty());
    let gone = store.bot_dispatch_state(&id(1)).await.unwrap();
    assert_eq!(gone, BotDispatchState::default());
    assert_eq!(store.bot_assignments(&id(2)).await.unwrap().len(), 1);
    let wakes = store.queued_bot_wakes().await.unwrap();
    assert!(wakes.len() == 1 && wakes[0].bot_id == id(2));
}

#[tokio::test]
async fn a_database_of_an_older_host_gains_the_tables() {
    let (dir, store) = store().await;
    for table in ["botWakes", "botAssignments", "botDispatchState"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table}")))
            .execute(store.pool())
            .await
            .unwrap();
    }
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(store.management_bots().await.unwrap().bots.len(), 2);
    let item = reach(&store, 1, 1, &[State::Running, State::Reported]).await;
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(store.bot_assignment(&item.id).await.unwrap(), Some(item));
    assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_notice_is_sent_once_and_counts_only_when_it_was_sent() {
    let (_dir, store) = store().await;
    let at = start();
    for n in 1..=2 {
        store.create_bot_assignment(new(1, n), at).await.unwrap();
        for to in [State::Running, State::Reported] {
            let event = event(State::Preparing, to);
            store
                .advance_bot_assignment(&id(1000 + n), event, at)
                .await
                .unwrap();
        }
    }
    let wakes = store.queued_bot_wakes().await.unwrap();
    let ids: Vec<_> = wakes.iter().map(|wake| wake.id.clone()).collect();
    store.block_bot_wakes(&id(11), "busy").await.unwrap();
    store.claim_bot_wakes(&ids, "batch", at).await.unwrap();
    assert!(store.claim_bot_wakes(&ids, "other", at).await.is_err());
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());

    store.finish_bot_wakes("batch", false).await.unwrap();
    assert_eq!(store.queued_bot_wakes().await.unwrap().len(), 2);
    assert_eq!(store.bot_wake_batches_since(&id(1), at).await.unwrap(), 0);

    store.claim_bot_wakes(&ids, "again", at).await.unwrap();
    store.finish_bot_wakes("again", true).await.unwrap();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
    assert_eq!(store.bot_wake_batches_since(&id(1), at).await.unwrap(), 1);
}

#[tokio::test]
async fn a_notice_about_work_that_went_on_is_not_current() {
    let (_dir, store) = store().await;
    let at = start();
    store.create_bot_assignment(new(1, 1), at).await.unwrap();
    let work = id(1001);
    let advance = |from, to| store.advance_bot_assignment(&work, event(from, to), at);
    advance(State::Preparing, State::Running).await.unwrap();
    let (reported, _) = advance(State::Running, State::Reported).await.unwrap();
    let wake = store.queued_bot_wakes().await.unwrap().remove(0);
    assert!(wake.is_current(&reported));
    let (running, _) = advance(State::Reported, State::Running).await.unwrap();
    assert!(!wake.is_current(&running));
    let (again, _) = advance(State::Running, State::Reported).await.unwrap();
    assert!(!wake.is_current(&again));
    store.consume_bot_assignment_wakes(&work).await.unwrap();
    assert!(store.queued_bot_wakes().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_pause_of_the_user_ends_only_when_the_user_says_so() {
    let (_dir, store) = store().await;
    let at = start();
    store.create_bot_assignment(new(1, 1), at).await.unwrap();
    store.pause_bot_dispatch(&id(1)).await.unwrap();
    for (from, to) in [
        (State::Preparing, State::Running),
        (State::Running, State::Reported),
        (State::Reported, State::Accepted),
    ] {
        store
            .advance_bot_assignment(&id(1001), event(from, to), at)
            .await
            .unwrap();
    }
    let refused = store.create_bot_assignment(new(1, 2), at).await;
    assert_eq!(refused.unwrap_err().to_string(), BOT_WORK_PAUSED);
    store.resume_bot_dispatch(&id(1), at).await.unwrap();
    store.create_bot_assignment(new(1, 2), at).await.unwrap();
}

#[tokio::test]
async fn work_of_an_older_host_can_be_held_and_outlives_a_restart() {
    let (dir, store) = store().await;
    reach(&store, 1, 1, &[State::Running]).await;
    for column in [
        "background",
        "backgroundUntil",
        "untold",
        "workerBotId",
        "originBotId",
        "rootId",
        "parentId",
        "depth",
        "originHostId",
        "hostId",
    ] {
        let drop = format!("ALTER TABLE botAssignments DROP COLUMN {column}");
        sqlx::query(sqlx::AssertSqlSafe(drop)).execute(store.pool()).await.unwrap();
    }
    store.pool().close().await;
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let old = store.bot_assignment(&id(1001)).await.unwrap().unwrap();
    assert!(old.background.is_empty() && old.background_until.is_none() && !old.untold);
    assert_eq!(
        (&old.worker_bot_id, &old.chain.root_id, old.chain.depth),
        (&None, &None, 1)
    );

    let running = [("tests".to_owned(), "shell".to_owned())];
    let hold = Duration::minutes(20);
    let (_, until) = store
        .note_background_work(&old.id, &running, hold, start())
        .await
        .unwrap();
    let until = until.unwrap();
    assert!(store.hold_bot_report(&old.id, Some("They run."), &[], until, start()).await.unwrap());
    store.pool().close().await;
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let held = store.held_bot_reports().await.unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].background_until, Some(until));
    assert_eq!((held[0].report.as_deref(), held[0].untold), (Some("They run."), true));
}

#[tokio::test]
async fn peer_work_survives_restart_and_replays_once() {
    let (dir, store) = super::room_store_tests::room().await;
    let mut work = new(1, 3);
    work.bot_id = USER_ASSIGNMENTS.into();
    work.chat_id.clear();
    let assignment = work.id.clone();
    let message = || NewRoomMessage {
        id: id(31),
        project_id: Some("project".into()),
        workspace_id: Some("workspace-3".into()),
        text: "task".into(),
        reply_to: None,
        target: Some(RoomTarget {
            kind: RoomTargetKind::Assignment,
            id: assignment.clone(),
            name: "Worker".into(),
        }),
        attachments: vec![],
    };
    let scope = Some(("[\"me\",\"origin\",\"key\"]", "command", "body"));
    store
        .create_scoped_assignment(work, message(), start(), scope)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(store.peer_counts("me", "origin").await.unwrap(), (1, 0));
    assert!(store
        .peer_command("other", "command")
        .await
        .unwrap()
        .is_none());
    let mut retry = new(1, 4);
    retry.bot_id = USER_ASSIGNMENTS.into();
    assert!(store
        .create_scoped_assignment(retry, message(), start(), scope)
        .await
        .is_err());
    store
        .advance_bot_assignment(
            &assignment,
            event(State::Preparing, State::Running),
            start(),
        )
        .await
        .unwrap();
    store
        .remember_remote("target", "command", "body")
        .await
        .unwrap();
    assert!(store
        .remember_remote("target", "command", "other")
        .await
        .is_err());
    let page = store.peer_events(&assignment, 0).await.unwrap();
    assert_eq!(page["version"], 2);
    store
        .save_remote_events("target", "command", 0, page["events"].as_array().unwrap())
        .await
        .unwrap();
    store
        .advance_bot_assignment(&assignment, event(State::Running, State::Reported), start())
        .await
        .unwrap();
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let pending = store.remote_pending("target").await.unwrap();
    assert_eq!(pending[0].1, 2);
    let page = store.peer_events(&assignment, 2).await.unwrap();
    let events = page["events"].as_array().unwrap();
    assert_eq!(events[0]["report"], "Done");
    assert!(store
        .save_remote_events("target", "command", 1, events)
        .await
        .is_err());
    for _ in 0..2 {
        store
            .save_remote_events("target", "command", 2, events)
            .await
            .unwrap();
    }
    assert_eq!(
        store
            .remote_reports("target", "command", 2)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(store
        .remote_reports("other", "command", 0)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(store.peer_counts("me", "origin").await.unwrap(), (0, 1));
}
