use super::*;

fn listened() -> (State, Arc<Mutex<Vec<String>>>) {
    let told = Arc::new(Mutex::new(Vec::new()));
    let heard = told.clone();
    let mut s = State::new(ManagementProvider::Claude);
    s.management_session_id = Some("chat".into());
    s.on_change = Some(Arc::new(move |id| heard.lock().unwrap().push(id)));
    s.phase = Phase::Ready;
    s.announce();
    told.lock().unwrap().clear();
    (s, told)
}

fn count(told: &Arc<Mutex<Vec<String>>>) -> usize {
    std::mem::take(&mut *told.lock().unwrap()).len()
}

fn words() -> Value {
    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"word"}})
}

#[test]
fn a_change_is_told_once_and_streamed_words_are_not() {
    let (mut s, told) = listened();
    s.announce();
    assert_eq!(count(&told), 0);
    s.phase = Phase::Queued;
    s.announce();
    assert_eq!(count(&told), 1);
    s.phase = Phase::Running;
    for _ in 0..5 {
        if let Some(event) = s.digest(words(), false) {
            s.push(event);
        }
        s.announce_idle_report();
        s.announce();
        s.announce_delayed();
    }
    assert_eq!(count(&told), 0);
    s.finish_turn();
    s.notify_changed();
    s.announce();
    assert_eq!(count(&told), 1);
}

#[test]
fn everything_an_idle_chat_shows_is_told() {
    let changes: [fn(&mut State); 6] = [
        |s| s.config_change_pending = true,
        |s| s.config_change_pending = false,
        |s| s.mcp_discovered = true,
        |s| s.history_error = true,
        |s| s.phase = Phase::Stopping,
        |s| s.shutdown_outcome = Some("graceful"),
    ];
    let (mut s, told) = listened();
    for (at, change) in changes.into_iter().enumerate() {
        change(&mut s);
        s.announce();
        assert_eq!(count(&told), 1, "change {at}");
    }
}

#[test]
fn a_burst_while_idle_becomes_one_notice() {
    let (mut s, told) = listened();
    for _ in 0..20 {
        if let Some(event) = s.digest(words(), false) {
            s.push(event);
        }
        s.announce_idle_report();
        s.announce();
    }
    assert_eq!(count(&told), 0);
    s.announce_delayed();
    s.announce_delayed();
    assert_eq!(count(&told), 1);
}

#[test]
fn only_the_first_saved_messages_of_a_turn_are_told() {
    let (mut s, told) = listened();
    s.phase = Phase::Running;
    s.announce();
    assert_eq!(count(&told), 1);
    s.announce_saved();
    s.announce_saved();
    assert_eq!(count(&told), 1);
    s.finish_turn();
    s.notify_changed();
    s.announce_saved();
    assert_eq!(count(&told), 2);
}

#[test]
fn an_aborted_run_is_told() {
    let (s, told) = listened();
    let shared = Arc::new(Mutex::new(s));
    drop(FinishGuard {
        shared: shared.clone(),
        notify: None,
    });
    assert_eq!(state(&shared).phase, Phase::Failed);
    assert_eq!(count(&told), 1);
}
