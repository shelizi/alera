use super::super::bot_assignment_store_tests::{id, new, start, store};
use super::super::bot_wake_store::BotWakeCause;
use super::super::connector_store::{Connector, SlackConfig};
use super::claims::{
    trim_history, ExternalCaller, MAX_EXTERNAL_QUESTIONS, MAX_EXTERNAL_REPORTS,
};
use super::*;
use crate::runtime::{
    BotAssignmentEvent, BotAssignmentState as State, ExternalAgentChoice, ExternalProject,
};
use chrono::Duration;
use ExternalRefusal as No;

const DOT: ExternalCaller<'static> = ExternalCaller {
    agent_id: "dot",
    grant_id: "grant-1",
};
const OTHER: ExternalCaller<'static> = ExternalCaller {
    agent_id: "other",
    grant_id: "grant-2",
};

/// The access the user of this computer opened, with one Agent.
async fn open(store: &RuntimeStore) {
    let project = ExternalProject {
        project_id: "project".into(),
        allow_write: true,
        allow_commands: false,
    };
    let revision = store.external_settings().await.unwrap().revision;
    store
        .set_external_access(revision, true, &[project], &[], start())
        .await
        .unwrap()
        .unwrap();
    store
        .see_external_grant("grant-1", "Dot", true, start())
        .await
        .unwrap();
    let agent = ExternalAgentChoice::New {
        agent_id: "dot".into(),
        display_name: "Dot".into(),
    };
    store
        .confirm_external_grant("grant-1", agent, true, start())
        .await
        .unwrap();
}

async fn places(store: &RuntimeStore, places: u32) {
    store
        .update_external_agent("dot", None, None, Some(places))
        .await
        .unwrap();
}

fn external(n: u32) -> NewBotAssignment {
    NewBotAssignment {
        profile_id: "external:dot".into(),
        profile_name: "Dot".into(),
        agent_type: EXTERNAL_AGENT_TYPE.into(),
        ..new(1, n)
    }
}

async fn dispatch(store: &RuntimeStore, n: u32) -> Result<i64> {
    store
        .record_external_worktree(&format!("instance-{n}"), "base", start())
        .await?;
    let item = store.create_bot_assignment(external(n), start()).await?;
    Ok(store.external_work(&item.id).await?.unwrap().number)
}

async fn claim(store: &RuntimeStore, number: i64, hash: &str, minutes: i64) -> BotAssignment {
    let now = start() + Duration::minutes(minutes);
    store
        .claim_external_work(DOT, number, hash, now)
        .await
        .unwrap()
        .unwrap()
        .assignment
}

async fn used(store: &RuntimeStore, hash: &str, minutes: i64) -> Option<No> {
    let now = start() + Duration::minutes(minutes);
    store
        .use_external_claim(DOT, hash, now)
        .await
        .unwrap()
        .err()
}

fn report(failed: bool) -> BotAssignmentEvent {
    BotAssignmentEvent::ExternalReported {
        report: "Done".into(),
        failed,
    }
}

#[tokio::test]
async fn a_success_renews_the_lease_and_a_day_after_it_ran_out_the_work_is_lost() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    let item = claim(&store, number, "one", 0).await;
    assert_eq!(item.state, State::Running);
    assert_eq!(used(&store, "one", 29).await, None);
    assert_eq!(used(&store, "one", 58).await, None);
    // Nothing since, so it ran out thirty minutes later.
    assert_eq!(used(&store, "one", 88).await, Some(No::LeaseExpired));
    // A refused call did not renew it.
    assert_eq!(used(&store, "one", 88).await, Some(No::LeaseExpired));
    let day = 88 + 24 * 60;
    let early = start() + Duration::minutes(day - 1);
    assert!(!store.abandon_external_work(&item.id, early).await.unwrap());
    // The same Agent may claim it again until then.
    assert_eq!(
        claim(&store, number, "two", 100).await.state,
        State::Running
    );
    assert_eq!(used(&store, "one", 101).await, Some(No::ClaimInvalid));
    let late = start() + Duration::minutes(130 + 24 * 60);
    assert!(store.abandon_external_work(&item.id, late).await.unwrap());
    let lost = store.bot_assignment(&item.id).await.unwrap().unwrap();
    assert_eq!(lost.state, State::Lost);
    let refused = store.claim_external_work(DOT, number, "three", late).await;
    assert_eq!(refused.unwrap().err(), Some(No::WorkClosed));
}

#[tokio::test]
async fn one_claim_lasts_eight_hours_at_most() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    claim(&store, number, "one", 0).await;
    for minutes in (25..480).step_by(25) {
        assert_eq!(used(&store, "one", minutes).await, None, "{minutes}");
    }
    assert_eq!(used(&store, "one", 480).await, Some(No::LeaseExpired));
}

#[tokio::test]
async fn another_agent_finds_no_work_and_a_replaced_grant_has_no_claim() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    for wanted in [number, number + 7] {
        let refused = store
            .claim_external_work(OTHER, wanted, "x", start())
            .await
            .unwrap();
        assert_eq!(refused.err(), Some(No::NoSuchWork));
    }
    claim(&store, number, "one", 0).await;
    let stolen = store.use_external_claim(OTHER, "one", start()).await;
    assert_eq!(stolen.unwrap().err(), Some(No::ClaimInvalid));
    let newer = ExternalCaller {
        grant_id: "grant-3",
        ..DOT
    };
    let replaced = store.use_external_claim(newer, "one", start()).await;
    assert_eq!(replaced.unwrap().err(), Some(No::ClaimInvalid));
    // The work stays, and the Agent claims it again with its new grant.
    let again = store
        .claim_external_work(newer, number, "two", start())
        .await;
    assert_eq!(again.unwrap().unwrap().assignment.state, State::Running);
}

#[tokio::test]
async fn a_question_pauses_the_lease_until_it_is_claimed_with_the_answer() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    let item = claim(&store, number, "one", 0).await;
    let asked = store
        .ask_external_question(DOT, "one", "Which one?", start())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(asked.state, State::NeedsInput);
    assert_eq!(used(&store, "one", 1).await, Some(No::WaitingForAnswer));
    let early = store.claim_external_work(DOT, number, "two", start()).await;
    assert_eq!(early.unwrap().err(), Some(No::WaitingForAnswer));
    let kind = store
        .post_external_message(&item.id, "lead", "The first", start())
        .await
        .unwrap();
    assert_eq!(kind, "answer");
    // The pause does not count, however long it was.
    let claimed = store
        .claim_external_work(DOT, number, "two", start() + Duration::days(3))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.assignment.state, State::Running);
    let unread: Vec<_> = claimed
        .messages
        .iter()
        .filter(|message| !message.read && message.author != "agent")
        .map(|message| message.text.as_str())
        .collect();
    assert_eq!(unread, ["The first"]);
    // A second question before any report wakes the Bot again.
    let day = start() + Duration::days(3);
    store
        .ask_external_question(DOT, "two", "And then?", day)
        .await
        .unwrap()
        .unwrap();
    let wakes = store.queued_bot_wakes().await.unwrap();
    let asked = wakes
        .iter()
        .filter(|wake| wake.cause == BotWakeCause::NeedsInput)
        .count();
    assert_eq!(asked, 2);
}

#[tokio::test]
async fn feedback_opens_a_report_again_and_a_failure_ends_the_work() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    let item = claim(&store, number, "one", 0).await;
    let done = store
        .report_external_work(DOT, "one", "Done", "Done".into(), false, start())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((done.state, done.turn_sequence), (State::Reported, 1));
    assert_eq!(used(&store, "one", 1).await, Some(No::WorkClosed));
    // A replaced grant learns nothing about the work.
    let newer = ExternalCaller {
        grant_id: "grant-3",
        ..DOT
    };
    let replaced = store.use_external_claim(newer, "one", start()).await;
    assert_eq!(replaced.unwrap().err(), Some(No::ClaimInvalid));
    let closed = store.claim_external_work(DOT, number, "two", start()).await;
    assert_eq!(closed.unwrap().err(), Some(No::WorkClosed));
    store
        .post_external_message(&item.id, "lead", "One more test", start())
        .await
        .unwrap();
    assert_eq!(claim(&store, number, "two", 5).await.state, State::Running);
    let failed = store
        .report_external_work(DOT, "two", "Cannot", "Cannot".into(), true, start())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(failed.state, State::Failed);
    assert_eq!(report(true).state(), State::Failed);
    assert_eq!(report(false).state(), State::Reported);
}

#[tokio::test]
async fn dispatch_needs_a_shared_project_a_fresh_worktree_and_a_free_place() {
    let (_dir, store) = store().await;
    // Until the user opens it, nothing is shared.
    let refused = dispatch(&store, 1).await.unwrap_err();
    assert_eq!(refused.to_string(), EXTERNAL_UNAVAILABLE);
    open(&store).await;
    let unprepared = store.create_bot_assignment(external(2), start()).await;
    assert_eq!(
        unprepared.unwrap_err().to_string(),
        EXTERNAL_NEEDS_FRESH_WORKTREE
    );
    dispatch(&store, 3).await.unwrap();
    let full = dispatch(&store, 4).await.unwrap_err();
    assert_eq!(full.to_string(), EXTERNAL_BUSY);
    places(&store, 2).await;
    let second = dispatch(&store, 4).await.unwrap();
    assert_eq!(
        dispatch(&store, 5).await.unwrap_err().to_string(),
        EXTERNAL_BUSY
    );
    // Two at a time keep claims of their own, and lowering stops neither.
    claim(&store, second - 1, "first", 0).await;
    claim(&store, second, "second", 0).await;
    places(&store, 1).await;
    assert_eq!(used(&store, "first", 1).await, None);
    assert_eq!(used(&store, "second", 1).await, None);
    sqlx::query("DELETE FROM externalProjects")
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(used(&store, "first", 2).await, Some(No::ProjectNotShared));
    let unshared = dispatch(&store, 6).await.unwrap_err();
    assert_eq!(unshared.to_string(), EXTERNAL_NOT_SHARED);
}

#[tokio::test]
async fn opening_the_database_again_keeps_the_work_as_it_was() {
    let (dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    claim(&store, number, "one", 0).await;
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    assert_eq!(used(&store, "one", 1).await, None);
    let work = store.external_work_numbered(number).await.unwrap().unwrap();
    assert_eq!((work.assignment_id, work.claimed), (id(1001), true));
}

#[tokio::test]
async fn a_connector_without_subagents_leaves_one_place() {
    let (_dir, store) = store().await;
    open(&store).await;
    places(&store, 4).await;
    let connector = Connector {
        id: "con".into(),
        kind: "slack".into(),
        name: "Slack".into(),
        enabled: true,
        projects: Vec::new(),
        config: SlackConfig {
            use_subagents: false,
            ..SlackConfig::default()
        },
        token_ref: None,
        webhook_ref: None,
        problem: None,
        notify_problem: None,
    };
    store.save_connector(&connector, start()).await.unwrap();
    dispatch(&store, 1).await.unwrap();
    let refused = dispatch(&store, 2).await.unwrap_err();
    assert_eq!(refused.to_string(), EXTERNAL_BUSY);
}

#[test]
fn old_progress_goes_first_from_a_long_history() {
    let message = |n: usize, author: &str, kind: &str, size: usize| ExternalMessage {
        id: n.to_string(),
        author: author.into(),
        kind: kind.into(),
        text: "x".repeat(size),
        created_at: start(),
        read: false,
    };
    let mut all = vec![message(0, "lead", "note", 10)];
    all.extend((1..=45).map(|n| message(n, "agent", "note", 10)));
    let kept = trim_history(all);
    assert_eq!(kept.len(), 40);
    assert_eq!((kept[0].id.as_str(), kept[1].id.as_str()), ("0", "7"));
    let large = (0..4)
        .map(|n| message(n, "lead", "note", 10 * 1024))
        .collect();
    let kept = trim_history(large);
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[0].id, "1");
}

#[tokio::test]
async fn one_piece_of_work_asks_only_so_often_and_keeps_only_the_newest_notes() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    let now = start();
    for round in 0..MAX_EXTERNAL_QUESTIONS {
        let hash = format!("claim-{round}");
        let item = claim(&store, number, &hash, 0).await;
        let asked = store.ask_external_question(DOT, &hash, "Which?", now).await;
        assert!(asked.unwrap().is_ok(), "{round}");
        store
            .post_external_message(&item.id, "lead", "That one", now)
            .await
            .unwrap();
    }
    let item = claim(&store, number, "last", 0).await;
    let asked = store.ask_external_question(DOT, "last", "And?", now).await;
    assert_eq!(asked.unwrap().err(), Some(No::LimitReached));

    for n in 0..50 {
        let note = format!("note {n}");
        let noted = store.add_external_progress(DOT, "last", &note, now).await;
        assert!(noted.unwrap().is_ok());
    }
    let messages = store.external_messages(&item.id).await.unwrap();
    let notes: Vec<_> = messages
        .iter()
        .filter(|message| message.author == "agent" && message.kind == "note")
        .collect();
    assert_eq!(notes.len(), 40);
    assert_eq!(notes.first().unwrap().text, "note 10");

    // Its own word that it failed does not count against the lead.
    let reported = store
        .report_external_work(DOT, "last", "No", "No".into(), true, now)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reported.state, State::Failed);
    let dispatched = store.bot_dispatch_state(&reported.bot_id).await.unwrap();
    assert_eq!(dispatched.consecutive_failures, 0);
}

#[tokio::test]
async fn work_that_is_sent_back_may_ask_and_report_again() {
    let (_dir, store) = store().await;
    open(&store).await;
    let number = dispatch(&store, 1).await.unwrap();
    let now = start();
    for round in 0..MAX_EXTERNAL_QUESTIONS {
        let hash = format!("claim-{round}");
        let item = claim(&store, number, &hash, 0).await;
        let asked = store.ask_external_question(DOT, &hash, "Which?", now).await;
        assert!(asked.unwrap().is_ok(), "{round}");
        store
            .post_external_message(&item.id, "lead", "That one", now)
            .await
            .unwrap();
    }
    // More reports than one round allows, each followed by a return.
    for round in 0..=MAX_EXTERNAL_REPORTS {
        let hash = format!("round-{round}");
        let item = claim(&store, number, &hash, 0).await;
        let reported = store
            .report_external_work(DOT, &hash, "Done", "Done".into(), false, now)
            .await
            .unwrap();
        assert!(reported.is_ok(), "{round}");
        let kind = store
            .post_external_message(&item.id, "lead", "Again", now)
            .await
            .unwrap();
        assert_eq!(kind, "feedback");
    }
    claim(&store, number, "after", 0).await;
    let asked = store
        .ask_external_question(DOT, "after", "And now?", now)
        .await;
    assert!(asked.unwrap().is_ok());
}
