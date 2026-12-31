//! How a conversation ends: by a stop, by itself or by a fault. What was open
//! then is told as unknown, never as done.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A turn that runs, with one message behind it and a change on its way.
fn working(phase: Phase) -> Shared {
    let mut s = State::new(ManagementProvider::Claude);
    s.turn = Some("turn".into());
    s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
    s.config_change_pending = true;
    s.held.push_back(joining::HeldPrompt::new(
        "held".into(),
        "later".into(),
        "later".into(),
        None,
        None,
        Vec::new(),
        None,
        Value::Null,
    ));
    s.phase = phase;
    Arc::new(Mutex::new(s))
}

fn interrupted(s: &State) -> usize {
    let events = s.events.iter();
    events
        .filter(|e| e.value["kind"] == "turnInterrupted" && e.value["outcome"] == "unknown")
        .count()
}

#[test]
fn the_end_of_the_program_closes_what_was_open_once() {
    for (phase, result, after) in [
        (Phase::Stopping, Ok(()), Phase::Stopped),
        (Phase::Stopping, Err(AcpError::Closed), Phase::Stopped),
        (Phase::Running, Ok(()), Phase::Stopped),
        (Phase::Running, Err(AcpError::Closed), Phase::Failed),
        (Phase::Cancelling, Err(AcpError::Timeout), Phase::Failed),
    ] {
        let shared = working(phase);
        // The program ends first and the history is saved after it.
        close_run_admission(&shared, &result);
        close_run_admission(&shared, &result);
        let s = state(&shared);
        assert_eq!(s.phase, after, "{phase:?}");
        assert_eq!(s.error.is_some(), after == Phase::Failed, "{phase:?}");
        assert_eq!(interrupted(&s), 1);
        assert!(s.turn.is_none() && s.mcp_token.is_none());
        assert!(!s.config_change_pending);
        assert_eq!(
            s.config_change_error.as_deref(),
            Some("Configuration change outcome is unknown.")
        );
        // Messages nobody sent yet are not lost with it.
        assert_eq!(s.held.len(), 1);
    }
}

#[test]
fn an_error_of_the_agent_keeps_its_code() {
    let shared = working(Phase::Running);
    close_run_admission(&shared, &Err(AcpError::Remote(-32000)));
    assert_eq!(state(&shared).remote_error_code, Some(-32000));
}

#[test]
fn a_task_that_disappears_is_a_fault_unless_it_was_stopped() {
    for (phase, after, outcome) in [
        (Phase::Running, Phase::Failed, None),
        (Phase::Stopping, Phase::Stopped, Some("unconfirmed")),
    ] {
        let shared = working(phase);
        if phase == Phase::Stopping {
            state(&shared).shutdown_outcome = Some("pending");
        }
        let told = Arc::new(AtomicUsize::new(0));
        let counted = told.clone();
        drop(FinishGuard {
            shared: shared.clone(),
            notify: Some(Box::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })),
        });
        let s = state(&shared);
        assert_eq!((s.phase, s.shutdown_outcome), (after, outcome));
        assert_eq!(s.error.is_some(), after == Phase::Failed);
        assert_eq!(told.load(Ordering::SeqCst), 1);
        assert_eq!(interrupted(&s), 1);
    }
}

#[tokio::test]
async fn a_stop_that_nobody_can_hear_ends_the_task() {
    for (phase, outcome) in [
        (Phase::Starting, "forcedDuringSetup"),
        (Phase::Running, "forcedQueueUnavailable"),
    ] {
        let shared = working(phase);
        let (commands, _sent) = mpsc::channel(1);
        commands.try_send(Command::ExchangeTools).unwrap();
        let run = Run {
            shared: shared.clone(),
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        };
        run.request_stop();
        for _ in 0..100 {
            if run.task.is_finished() {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(run.task.is_finished(), "{phase:?}");
        let s = state(&shared);
        assert_eq!(s.phase, Phase::Stopping);
        assert_eq!(s.shutdown_outcome, Some(outcome));
        assert!(s.mcp_token.is_none());
    }
}
