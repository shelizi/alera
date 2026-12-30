use super::*;

fn answer(position: u64) -> Value {
    json!({
        "id": 7,
        "type": "setOutputPaused",
        "payload": { "sessionId": format!("{RECEIPT_SESSION}{position}"), "paused": false }
    })
}

fn position(question: &Value) -> u64 {
    assert_eq!(question["event"], "outputResyncRequired");
    question["payload"]["sessionId"]
        .as_str()
        .unwrap()
        .strip_prefix(RECEIPT_SESSION)
        .unwrap()
        .parse()
        .unwrap()
}

/// Output of `frames` Relay frames that is written at once.
fn write_output(window: &Arc<RelaySendWindow>, frames: usize) -> bool {
    let Some(places) = window.accept_output((frames - 1) * 48 * 1024 + 1) else {
        return false;
    };
    assert_eq!(places.frames, frames);
    window.sent(frames);
    true
}

#[tokio::test(start_paused = true)]
async fn output_stops_at_the_limit_and_goes_on_after_an_answer() {
    let window = Arc::new(RelaySendWindow::default());
    for _ in 0..INITIAL_OUTPUT_FRAMES {
        assert!(write_output(&window, 1));
    }
    assert!(!write_output(&window, 1));
    assert!(!window.has_output_room());

    assert_eq!(window.next_step(None).await, NextStep::Ask);
    let asked = position(&window.ask());
    assert_eq!(asked, INITIAL_OUTPUT_FRAMES as u64 + 1);
    assert!(!window.should_ask(), "one question at a time");

    assert!(window.take_answer(&answer(asked)));
    assert!(window.has_output_room());
    assert!(write_output(&window, 1));
}

#[tokio::test(start_paused = true)]
async fn accepted_output_counts_before_it_is_written() {
    let window = Arc::new(RelaySendWindow::default());
    let queued = (0..INITIAL_OUTPUT_FRAMES)
        .map(|_| window.accept_output(1).unwrap())
        .collect::<Vec<_>>();
    assert!(window.accept_output(1).is_none());
    drop(queued);
    assert!(window.accept_output(1).is_some());
}

/// Fewer frames than usually lead to a question must not leave refused output
/// waiting forever.
#[tokio::test(start_paused = true)]
async fn refused_output_asks_even_after_a_few_frames() {
    let window = Arc::new(RelaySendWindow::default());
    window.lock().limit = MIN_OUTPUT_FRAMES;
    window.sent(MIN_OUTPUT_FRAMES);
    assert!(!window.should_ask());
    assert!(!window.has_output_room());
    assert_eq!(window.next_step(None).await, NextStep::Ask);
}

#[tokio::test(start_paused = true)]
async fn a_reply_waits_only_when_the_relay_has_no_place_for_it() {
    let window = Arc::new(RelaySendWindow::default());
    window.sent(10);
    assert_eq!(window.next_step(Some(5)).await, NextStep::Write);
    assert_eq!(window.next_step(Some(6)).await, NextStep::Ask);
    let asked = position(&window.ask());

    let waiting = tokio::spawn({
        let window = window.clone();
        async move { window.next_step(Some(6)).await }
    });
    tokio::task::yield_now().await;
    assert!(!waiting.is_finished());
    assert!(window.take_answer(&answer(asked)));
    assert_eq!(waiting.await.unwrap(), NextStep::Write);
}

/// More than the Relay can queue at all goes out alone, as before.
#[tokio::test(start_paused = true)]
async fn a_reply_that_never_fits_is_not_held_forever() {
    let window = RelaySendWindow::default();
    window.sent(1);
    assert_eq!(window.next_step(Some(22)).await, NextStep::Write);
}

#[tokio::test(start_paused = true)]
async fn a_slow_client_gets_less_at_once_and_a_fast_one_more() {
    let window = Arc::new(RelaySendWindow::default());
    let round = |wait: Duration| {
        let window = window.clone();
        async move {
            window.sent(ASK_AFTER_FRAMES);
            let asked = position(&window.ask());
            tokio::time::advance(wait).await;
            window.take_answer(&answer(asked));
            let limit = window.lock().limit;
            limit
        }
    };
    assert_eq!(round(Duration::from_secs(3)).await, MIN_OUTPUT_FRAMES);
    assert_eq!(round(Duration::from_secs(3)).await, MIN_OUTPUT_FRAMES);
    assert_eq!(round(Duration::from_secs(1)).await, MIN_OUTPUT_FRAMES);
    for _ in 0..8 {
        round(Duration::from_millis(50)).await;
    }
    assert_eq!(window.lock().limit, MAX_OUTPUT_FRAMES);
}

#[tokio::test(start_paused = true)]
async fn a_client_that_never_answers_is_served_as_before() {
    let window = Arc::new(RelaySendWindow::default());
    window.sent(12);
    let asked = position(&window.ask());
    let started = Instant::now();
    assert_eq!(window.next_step(Some(8)).await, NextStep::Write);
    assert!(started.elapsed() >= FIRST_ANSWER_WAIT);
    assert!(write_output(&window, 3));
    assert!(!window.should_ask());

    // A late answer shows that the line is only slow.
    window.take_answer(&answer(asked));
    window.sent(10);
    assert!(!window.has_output_room());
}

#[tokio::test(start_paused = true)]
async fn a_client_that_answered_once_is_waited_for() {
    let window = Arc::new(RelaySendWindow::default());
    window.sent(4);
    window.take_answer(&answer(position(&window.ask())));
    window.sent(14);
    window.ask();
    let wait = tokio::time::timeout(FIRST_ANSWER_WAIT * 4, window.next_step(Some(1)));
    assert!(wait.await.is_err());
}

#[test]
fn only_answers_to_the_questions_are_taken() {
    let window = RelaySendWindow::default();
    window.sent(5);
    for request in [
        json!({ "type": "setOutputPaused", "payload": { "sessionId": "s1", "paused": false } }),
        json!({ "type": "write", "payload": { "sessionId": format!("{RECEIPT_SESSION}1") } }),
        json!({ "type": "setOutputPaused" }),
    ] {
        assert!(!window.take_answer(&request));
    }
    // Taken, because no session has such a name, but it proves nothing.
    for position in [0, 6, u64::MAX] {
        assert!(window.take_answer(&answer(position)));
    }
    assert_eq!(window.lock().received, 0);
}
