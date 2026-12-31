#![cfg(test)]
//! A Relay client that cannot follow a burst gets it in pieces, as fast as it
//! proves what it received.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::json;
use tokio::sync::{mpsc, Semaphore};

use crate::terminal_host::client::{
    ClientFrame, ClientHandle, MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY,
};
use crate::terminal_host::client_budget::{
    ClientBudget, RELAY_RAW_SNAPSHOT_BYTES, RELAY_RUNTIME_BYTES,
};
use crate::terminal_host::protocol::decode_bytes;
use crate::terminal_host::relay_send_window::{RelaySendWindow, RELAY_OUTPUT_PIECE_BYTES};
use crate::terminal_host::session::Session;

use super::actor_test_harness::{local_client, test_actor};
use super::ServerActor;

const LOCAL: u64 = 1;
const RELAY: u64 = 2;

struct RelayClient {
    lane: mpsc::Receiver<ClientFrame>,
    budget: ClientBudget,
    output: Vec<u8>,
    /// The part of the output between the marks for stale output.
    stale: Vec<u8>,
    in_stale: bool,
    marks: usize,
    resyncs: usize,
}

impl RelayClient {
    /// Writes what is queued the way the Relay writer does, then answers that
    /// all of it arrived. Returns how many frames were on their way at most.
    fn receive(&mut self) -> usize {
        let window = self.budget.window().clone();
        let mut frames = 0;
        while let Ok(frame) = self.lane.try_recv() {
            let message = frame.as_json().unwrap();
            let count = RelaySendWindow::frames(serde_json::to_vec(&message).unwrap().len());
            window.sent(count);
            frames += count;
            if message["event"] == "output" {
                let data = decode_bytes(message["payload"].get("dataBase64")).unwrap();
                if self.in_stale {
                    self.stale.extend(&data);
                }
                self.output.extend(data);
            } else if message["event"] == "outputCatchUp" {
                assert_eq!(message["payload"]["sessionId"], "s1");
                self.in_stale = message["payload"]["active"].as_bool().unwrap();
                self.marks += 1;
            } else {
                assert_eq!(message["event"], "outputResyncRequired");
                assert_eq!(message["payload"]["sessionId"], "s1");
                self.resyncs += 1;
            }
        }
        let question = window.ask();
        assert!(window.take_answer(&json!({
            "type": "setOutputPaused",
            "payload": { "sessionId": question["payload"]["sessionId"], "paused": false }
        })));
        frames
    }
}

async fn relay_actor(
    dir: &tempfile::TempDir,
) -> (
    ServerActor,
    RelayClient,
    mpsc::UnboundedReceiver<ClientFrame>,
) {
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, lane) = mpsc::channel(MOBILE_CLIENT_TERMINAL_OUT_QUEUE_CAPACITY);
    let budget = ClientBudget::new(Arc::new(Semaphore::new(RELAY_RUNTIME_BYTES)));
    let mut relay = local_client(ClientHandle::new(control, terminal).with_budget(budget.clone()));
    relay.relay_client_id = Some("browser".into());
    let mut session = Session::driver_test_stub("s1", 120, 40);
    session.set_max_bytes(4 * 1024 * 1024);
    session.attach(RELAY);
    let actor = test_actor(
        dir,
        HashMap::from([(RELAY, relay)]),
        HashMap::from([("s1".to_string(), session)]),
    )
    .await;
    let client = RelayClient {
        lane,
        budget,
        output: Vec::new(),
        stale: Vec::new(),
        in_stale: false,
        marks: 0,
        resyncs: 0,
    };
    (actor, client, control_rx)
}

fn burst(bytes: usize) -> Vec<u8> {
    (0..bytes).map(|index| (index % 251) as u8).collect()
}

fn write(actor: &mut ServerActor, data: &[u8]) {
    actor.sessions.get_mut("s1").unwrap().append_output(data);
}

#[tokio::test]
async fn a_burst_arrives_whole_and_in_order_without_filling_the_relay() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    let mut expected = burst(400 * 1024);
    for batch in expected.chunks(64 * 1024) {
        write(&mut actor, batch);
        actor.flush_output_batch("s1");
    }
    assert!(actor.sessions["s1"].output_resync_pending(RELAY));

    let mut rounds = 0;
    while actor.sessions["s1"].output_resync_pending(RELAY) {
        // Without an answer another look must not send more.
        let queued = client.lane.len();
        actor.handle_output_resync_tick("s1".into(), RELAY);
        actor.handle_output_resync_tick("s1".into(), RELAY);
        assert!(queued == 0 || client.lane.len() <= queued + 1);
        assert!(client.receive() <= 10);
        rounds += 1;
        assert!(rounds < 50, "the client never caught up");
    }
    client.receive();
    assert_eq!(client.output, expected);
    assert_eq!(client.resyncs, 0);
    assert_eq!(actor.sessions["s1"].output_clients(), vec![RELAY]);

    write(&mut actor, b"live");
    actor.flush_output_batch("s1");
    client.receive();
    expected.extend(b"live");
    assert_eq!(client.output, expected);
}

/// The batch still waits for the local client when the Relay client catches up,
/// and already belongs to what that client missed.
#[tokio::test]
async fn a_waiting_batch_is_not_sent_twice() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    let (handle, mut local_lane) = ClientHandle::test_terminal_channels();
    actor.clients.insert(LOCAL, local_client(handle));
    let session = actor.sessions.get_mut("s1").unwrap();
    session.attach(LOCAL);
    session.mark_output_backpressured(RELAY);

    write(&mut actor, b"missed and waiting");
    assert_ne!(actor.sessions["s1"].output_batch_len(), 0);
    actor.handle_output_resync_tick("s1".into(), RELAY);
    actor.flush_output_batch("s1");
    client.receive();

    assert_eq!(client.output, b"missed and waiting");
    let local = local_lane.try_recv().unwrap().as_json().unwrap();
    assert_eq!(
        decode_bytes(local["payload"].get("dataBase64")).unwrap(),
        b"missed and waiting"
    );
    assert!(local_lane.try_recv().is_err());
}

#[tokio::test]
async fn a_client_too_far_behind_is_asked_to_take_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    let session = actor.sessions.get_mut("s1").unwrap();
    session.mark_output_backpressured(RELAY);
    write(&mut actor, &burst(RELAY_RAW_SNAPSHOT_BYTES + 1));

    actor.handle_output_resync_tick("s1".into(), RELAY);
    client.receive();
    assert_eq!(client.resyncs, 1);
    assert!(client.output.is_empty());

    let reply = actor.set_output_paused_for_client("s1", RELAY, false);
    assert_eq!(reply["delta"], false);
    let frames = RelaySendWindow::frames(serde_json::to_vec(&reply).unwrap().len());
    assert!(frames <= 13, "a snapshot has to fit the queue of the Relay");
}

/// Catches up until the client is live again.
fn catch_up(actor: &mut ServerActor, client: &mut RelayClient) {
    for _ in 0..50 {
        actor.handle_output_resync_tick("s1".into(), RELAY);
        client.receive();
        if !actor.sessions["s1"].output_resync_pending(RELAY) {
            return;
        }
    }
    panic!("the client never caught up");
}

/// Nobody waits any more for an answer to a query in the old part, but a
/// program that just started may wait for one in the new part.
#[tokio::test]
async fn only_the_stale_part_of_what_was_missed_is_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    let session = actor.sessions.get_mut("s1").unwrap();
    session.mark_output_backpressured(RELAY);
    let old = burst(300 * 1024 + 7);
    write(&mut actor, &old);
    actor.sessions.get_mut("s1").unwrap().age_output();
    write(&mut actor, b"new");

    catch_up(&mut actor, &mut client);

    assert_eq!(client.stale, old);
    assert_eq!(client.output, [&old[..], b"new"].concat());
    assert_eq!(client.marks, 2);
    assert!(!client.in_stale);

    write(&mut actor, b"live");
    actor.flush_output_batch("s1");
    client.receive();
    assert!(client.output.ends_with(b"newlive"));
    assert_eq!(client.stale, old);
}

/// The reply comes before the rest of the pieces, so they need the mark.
#[tokio::test]
async fn pieces_after_the_reply_to_a_resume_are_marked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    actor.set_output_paused_for_client("s1", RELAY, true);
    let old = burst(400 * 1024);
    write(&mut actor, &old);
    actor.sessions.get_mut("s1").unwrap().age_output();

    let reply = actor.set_output_paused_for_client("s1", RELAY, false);
    assert_eq!(reply["delta"], true);
    assert_eq!(reply["resumed"], false);
    client.receive();
    assert!(client.output.len() < old.len());
    assert!(client.in_stale, "more stale output follows");

    catch_up(&mut actor, &mut client);
    assert_eq!(client.stale, old);
    assert!(!client.in_stale);
}

#[tokio::test]
async fn a_snapshot_ends_the_stale_part() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, _client, _control) = relay_actor(&dir).await;
    let session = actor.sessions.get_mut("s1").unwrap();
    session.mark_output_backpressured(RELAY);
    session.set_sends_stale_output(RELAY, true);
    write(&mut actor, &burst(RELAY_RAW_SNAPSHOT_BYTES + 1));

    let reply = actor.set_output_paused_for_client("s1", RELAY, false);

    assert_eq!(reply["delta"], false);
    assert!(!actor.sessions["s1"].sends_stale_output(RELAY));
}

/// A terminal that the client paused itself stays paused.
#[tokio::test]
async fn a_pause_of_the_client_ends_the_catching_up() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut client, _control) = relay_actor(&dir).await;
    let session = actor.sessions.get_mut("s1").unwrap();
    session.mark_output_backpressured(RELAY);
    write(&mut actor, &burst(1024));
    actor.set_output_paused_for_client("s1", RELAY, true);

    actor.handle_output_resync_tick("s1".into(), RELAY);

    assert_eq!(client.receive(), 0);
    assert!(actor.sessions["s1"].output_clients().is_empty());
}

#[test]
fn a_piece_of_output_is_one_relay_frame() {
    let message = crate::terminal_host::protocol::event(
        "output",
        json!({
            "sessionId": "00000000-0000-0000-0000-000000000000",
            "dataBase64": crate::terminal_host::protocol::encode_bytes(&burst(
                RELAY_OUTPUT_PIECE_BYTES
            )),
        }),
    );
    assert_eq!(
        RelaySendWindow::frames(serde_json::to_vec(&message).unwrap().len()),
        1
    );
}
