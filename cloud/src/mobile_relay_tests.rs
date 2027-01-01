use super::*;

fn identity(account: Uuid, runtime: &str, client: &str, role: Role) -> PeerIdentity {
    PeerIdentity {
        account,
        runtime: runtime.into(),
        client: client.into(),
        role,
        proven: false,
        key_version: 1,
        client_key: if role == Role::Runtime {
            "runtime-key"
        } else {
            "mobile-key"
        }
        .into(),
        runtime_key: "runtime-key".into(),
        jti: Uuid::new_v4().to_string(),
        expires: Utc::now().timestamp() + 120,
    }
}
fn frame(id: &str, payload: &[u8]) -> Bytes {
    let mut data = disconnect_frame(id).to_vec();
    data.extend_from_slice(payload);
    data.into()
}
async fn recv(link: &mut PeerLink) -> Bytes {
    tokio::time::timeout(Duration::from_secs(1), link.next_frame())
        .await
        .unwrap()
        .unwrap()
        .bytes
}

#[tokio::test]
async fn opaque_payloads_and_ready_gate_are_account_runtime_and_client_scoped() {
    let hub = MobileRelay::new();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let mut runtime = hub
        .register(identity(a, "r", "r", Role::Runtime), true)
        .unwrap();
    let mut other = hub
        .register(identity(b, "r", "r", Role::Runtime), true)
        .unwrap();
    let mobile_id = identity(a, "r", "m", Role::Mobile);
    let mut mobile = hub.register(mobile_id.clone(), true).unwrap();
    let mut second = hub
        .register(identity(a, "r", "second", Role::Mobile), true)
        .unwrap();
    let payload = frame("m", &[0, 255, 0, 127, 0, 42]);
    mobile.forward(payload.clone()).unwrap();
    assert_eq!(recv(&mut runtime).await, payload);
    assert!(other.rx.try_recv().is_err());
    runtime.forward(payload.clone()).unwrap();
    assert!(mobile.rx.try_recv().is_err());
    runtime
        .peer_control("peer.ready", "m", &mobile_id.jti, None)
        .unwrap();
    runtime.forward(payload.clone()).unwrap();
    assert_eq!(recv(&mut mobile).await, payload);
    assert!(second.rx.try_recv().is_err());
    assert_eq!(
        mobile.forward(frame("second", b"spoof")),
        Err(RelayError::AccessDenied)
    );
    assert_eq!(
        mobile.forward(frame(MCP_ID, b"spoof")),
        Err(RelayError::InvalidArguments)
    );
    assert_eq!(
        mobile.peer_control("peer.ready", "second", "any", None),
        Err(RelayError::AccessDenied)
    );
}

#[tokio::test]
async fn replacement_disconnect_order_and_stale_generation_controls() {
    let hub = MobileRelay::new();
    let account = Uuid::new_v4();
    let mut runtime = hub
        .register(identity(account, "r", "r", Role::Runtime), true)
        .unwrap();
    let first_id = identity(account, "r", "m", Role::Mobile);
    let first = hub.register(first_id.clone(), true).unwrap();
    let mut first_guard = first.guard();
    first.forward(frame("m", b"old")).unwrap();
    let next_id = identity(account, "r", "m", Role::Mobile);
    let mut next = hub.register(next_id.clone(), true).unwrap();
    assert_eq!(first_guard.closed().await, 4001);
    assert_eq!(recv(&mut runtime).await, frame("m", b"old"));
    assert_eq!(recv(&mut runtime).await, disconnect_frame("m"));
    next.forward(frame("m", b"new")).unwrap();
    assert_eq!(recv(&mut runtime).await, frame("m", b"new"));
    drop(first);
    runtime
        .peer_control("peer.ready", "m", &first_id.jti, None)
        .unwrap();
    runtime
        .peer_control("peer.close", "m", &first_id.jti, Some(4004))
        .unwrap();
    runtime.forward(frame("m", b"stale")).unwrap();
    assert!(next.rx.try_recv().is_err());
    runtime
        .peer_control("peer.ready", "m", &next_id.jti, None)
        .unwrap();
    runtime.forward(frame("m", b"new-ack")).unwrap();
    assert_eq!(recv(&mut next).await, frame("m", b"new-ack"));
    let mut guard = next.guard();
    runtime
        .peer_control("peer.close", "m", &next_id.jti, Some(4004))
        .unwrap();
    assert_eq!(guard.closed().await, 4004);
    drop(next);
    assert!(runtime.rx.try_recv().is_err());
}

#[tokio::test]
async fn lease_renewal_preserves_connection_id_and_runtime_replacement_closes_mobiles() {
    let hub = MobileRelay::new();
    let account = Uuid::new_v4();
    let runtime_id = identity(account, "r", "r", Role::Runtime);
    let runtime = hub.register(runtime_id.clone(), true).unwrap();
    let mobile_id = identity(account, "r", "m", Role::Mobile);
    let mut mobile = hub.register(mobile_id.clone(), true).unwrap();
    assert!(matches!(
        hub.register(mobile_id.clone(), true),
        Err(RelayError::Replay)
    ));
    let mut renewed = mobile_id.clone();
    renewed.jti = Uuid::new_v4().to_string();
    renewed.expires += 1;
    mobile.renew(renewed.clone()).unwrap();
    assert_eq!(mobile.renew(renewed), Err(RelayError::InvalidCredential));
    runtime
        .peer_control("peer.ready", "m", &mobile_id.jti, None)
        .unwrap();
    runtime.forward(frame("m", b"after renewal")).unwrap();
    assert_eq!(recv(&mut mobile).await, frame("m", b"after renewal"));
    let mut old_guard = runtime.guard();
    let mut mobile_guard = mobile.guard();
    let replacement = hub
        .register(identity(account, "r", "r", Role::Runtime), true)
        .unwrap();
    assert_eq!(old_guard.closed().await, 4001);
    assert_eq!(mobile_guard.closed().await, 4002);
    drop(runtime);
    drop(mobile);
    assert!(hub
        .preflight(&identity(account, "r", "new", Role::Mobile))
        .is_ok());
    drop(replacement);
    assert_eq!(
        hub.preflight(&identity(account, "r", "new", Role::Mobile)),
        Err(RelayError::Offline)
    );
}

#[tokio::test]
async fn eight_mobiles_and_bounded_queue_fail_closed_without_dropping_fragments() {
    let hub = MobileRelay::new();
    let account = Uuid::new_v4();
    let runtime = hub
        .register(identity(account, "r", "r", Role::Runtime), false)
        .unwrap();
    let mut mobiles: Vec<_> = (0..MAX_MOBILES)
        .map(|i| {
            hub.register(
                identity(account, "r", &format!("m{i}"), Role::Mobile),
                false,
            )
            .unwrap()
        })
        .collect();
    assert!(matches!(
        hub.register(identity(account, "r", "ninth", Role::Mobile), false),
        Err(RelayError::Busy)
    ));
    let mut wrong = identity(account, "r", "m0", Role::Mobile);
    wrong.runtime_key = "different".into();
    assert!(matches!(
        hub.register(wrong, false),
        Err(RelayError::InvalidCredential)
    ));
    let mut mobile_guard = mobiles[0].guard();
    for _ in 0..QUEUE {
        runtime.forward(frame("m0", b"chunk")).unwrap();
    }
    runtime.forward(frame("m0", b"overflow")).unwrap();
    assert_eq!(mobile_guard.closed().await, 1013);
    assert!(hub.0.budget.available_permits() < BYTE_BUDGET);
    drop(mobiles.remove(0));
    // The runtime still holds the bounded disconnect notification.
    let mut runtime = runtime;
    assert_eq!(recv(&mut runtime).await, disconnect_frame("m0"));
    assert_eq!(hub.0.budget.available_permits(), BYTE_BUDGET);
    drop(mobiles);
}

#[test]
fn invalid_headers_and_oversized_frames_are_rejected() {
    for frame in [
        &[][..],
        &[0, 0][..],
        &[0, 2, b'a'][..],
        &[0, 1, 255][..],
        &[0, 1, 0][..],
    ] {
        assert!(frame_parts(frame).is_err());
    }
    assert!(frame_parts(&vec![0; FRAME_LIMIT + 1]).is_err());
}

#[tokio::test]
async fn hosts_have_their_own_places_and_leave_room_for_phones() {
    let hub = MobileRelay::new();
    let account = Uuid::new_v4();
    let mut runtime = hub
        .register(identity(account, "r", "r", Role::Runtime), true)
        .unwrap();
    let hosts: Vec<_> = (0..MAX_HOSTS)
        .map(|i| {
            let identity = identity(account, "r", &format!("h{i}"), Role::Host);
            hub.register(identity, false).unwrap()
        })
        .collect();
    let ninth = identity(account, "r", "ninth", Role::Host);
    assert_eq!(hub.preflight(&ninth), Err(RelayError::Busy));
    assert!(matches!(hub.register(ninth, false), Err(RelayError::Busy)));
    // The same ID as a Host, and neither pushes the other out.
    let mobile = hub
        .register(identity(account, "r", "h0", Role::Mobile), false)
        .unwrap();
    assert_eq!(hub.live_peers().unwrap().mobiles, 1);
    let keys = hub.presence_keys().unwrap();
    assert_eq!(keys.len(), 2);

    let route = hosts[0].identity.route();
    while hosts[0].forward(frame(&route, b"flood")).is_ok() {}
    mobile.forward(frame("h0", b"phone")).unwrap();
    assert_eq!(
        hosts[0].forward(frame("h0", b"forged")),
        Err(RelayError::AccessDenied)
    );
    for _ in 0..QUEUE - HOST_QUEUE_RESERVE {
        assert_eq!(recv(&mut runtime).await, frame(&route, b"flood"));
    }
    assert_eq!(recv(&mut runtime).await, frame("h0", b"phone"));

    // A Host that accepts no work says so with a code of its own.
    let mut guard = hosts[1].guard();
    let (route, id) = (hosts[1].identity.route(), hosts[1].identity.jti.clone());
    runtime
        .peer_control("peer.close", &route, &id, Some(4005))
        .unwrap();
    assert_eq!(guard.closed().await, 4005);
}
