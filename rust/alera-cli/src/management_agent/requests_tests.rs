use super::*;

#[tokio::test]
async fn management_mcp_proof_is_generation_bound_and_revoked_on_stop() {
    let mut manager = ManagementAgent::default();
    let (generation, token) = manager.test_capability();
    assert!(!manager.authorize_mcp("stale", &token, true));
    assert!(!manager.authorize_mcp(&generation, &"b".repeat(64), true));
    assert_eq!(manager.status()["mcpConnected"], false);
    assert!(manager.authorize_mcp(&generation, &token, true));
    assert_eq!(manager.status()["mcpConnected"], true);
    assert!(!manager.status().to_string().contains(&token));
    manager.stop(&generation).unwrap();
    assert!(!manager.authorize_mcp(&generation, &token, true));
    assert_eq!(manager.status()["mcpConnected"], false);
}

#[tokio::test]
async fn management_named_runs_route_prompts_tokens_and_stop_independently() {
    fn mock(
        id: &str,
        provider: ManagementProvider,
        token: &str,
    ) -> (Run, mpsc::Receiver<Command>, String) {
        let mut initial = State::new(provider);
        initial.management_session_id = Some(id.into());
        initial.phase = Phase::Ready;
        initial.mcp_token = Some(zeroize::Zeroizing::new(token.to_owned()));
        let gen = initial.generation.clone();
        let (commands, rx) = mpsc::channel(4);
        (
            Run {
                shared: Arc::new(Mutex::new(initial)),
                commands,
                task: tokio::spawn(std::future::pending()),
                persistence: None,
            },
            rx,
            gen,
        )
    }
    let first = uuid::Uuid::new_v4().to_string();
    let second = uuid::Uuid::new_v4().to_string();
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let (one, mut rx1, gen1) = mock(&first, ManagementProvider::Claude, &a);
    let (two, mut rx2, gen2) = mock(&second, ManagementProvider::Codex, &b);
    let mut owner = ManagementAgent {
        named: BTreeMap::from([(first.clone(), one), (second.clone(), two)]),
        ..Default::default()
    };
    assert_eq!(owner.active_count(), 2);
    assert!(owner.matches_scope(Some(&first), &gen1));
    assert!(!owner.matches_scope(Some(&second), &gen1));
    assert!(!owner.matches_scope(None, &gen1));
    assert!(owner.authorize_mcp(&gen1, &a, true));
    assert!(!owner.authorize_mcp(&gen2, &a, true));
    assert!(owner.authorize_mcp(&gen2, &b, true));
    let turn1 = owner.prompt(&gen1, "one".into()).unwrap()["turnId"]
        .as_str()
        .unwrap()
        .to_owned();
    let turn2 = owner.prompt(&gen2, "two".into()).unwrap()["turnId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(matches!(rx1.recv().await.unwrap(),Command::Prompt{text,..} if text=="one"));
    assert!(matches!(rx2.recv().await.unwrap(),Command::Prompt{text,..} if text=="two"));
    assert!(owner.cancel(&gen2, &turn1).is_err());
    owner.cancel(&gen1, &turn1).unwrap();
    assert!(matches!(rx1.recv().await.unwrap(), Command::Cancel { .. }));
    assert_eq!(owner.named_status(&second).unwrap()["turnId"], turn2);
    owner.stop(&gen1).unwrap();
    assert!(!owner.authorize_mcp(&gen1, &a, false));
    assert!(owner.authorize_mcp(&gen2, &b, false));
    assert_eq!(owner.named_status(&second).unwrap()["phase"], "queued");
    assert_eq!(
        owner.events(&gen2, 0, 8).unwrap()["items"][0]["event"]["text"],
        "two"
    );
}

#[tokio::test]
async fn direct_prompt_sends_host_context_only_on_the_wire() {
    let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Codex)));
    state(&shared).phase = Phase::Ready;
    let generation = state(&shared).generation.clone();
    let (commands, mut rx) = mpsc::channel(2);
    let manager = ManagementAgent {
        run: Some(Run {
            shared,
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        }),
        ..Default::default()
    };
    let original = "現在進度如何？";
    let appendix = "\n\n[Alera] Pending notices: a worker is still running.";
    manager
        .prompt_about(&generation, original.into(), Vec::new(), None, appendix)
        .unwrap();
    assert!(
        matches!(rx.try_recv().unwrap(), Command::Prompt { text, .. }
        if text == format!("{original}{appendix}"))
    );
    assert_eq!(
        manager.events(&generation, 0, 8).unwrap()["items"][0]["event"]["text"],
        original
    );
}

#[tokio::test]
async fn ui_admission_is_generation_bound_and_prevents_duplicate_actions() {
    let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Codex)));
    state(&shared).phase = Phase::Ready;
    let generation = state(&shared).generation.clone();
    let (commands, mut rx) = mpsc::channel(2);
    let manager = ManagementAgent {
        run: Some(Run {
            shared: shared.clone(),
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        }),
        ..Default::default()
    };
    assert_eq!(
        manager.prompt("stale", "hi".into()),
        Err(ManagerError::Stale)
    );
    let reply = manager.prompt(&generation, "hi".into()).unwrap();
    let turn = reply["turnId"].as_str().unwrap();
    {
        let run = manager.exact(&generation).unwrap();
        let mut s = state(&run.shared);
        assert!(s.status()["turnElapsedMs"].is_u64());
        // Without a turn there is nothing to time, whatever ran before.
        let turn = s.turn.take();
        assert!(s.status()["turnElapsedMs"].is_null());
        s.turn = turn;
    }
    let queued = manager.prompt(&generation, "duplicate".into()).unwrap();
    assert_eq!(queued["accepted"], true);
    assert_eq!(queued["queued"], true);
    assert!(queued["reason"].is_string());
    assert_eq!(
        state(&manager.exact(&generation).unwrap().shared).unread()[0]["text"],
        "duplicate"
    );
    assert!(!state(&manager.exact(&generation).unwrap().shared).reclaimable());
    assert!(matches!(rx.recv().await.unwrap(), Command::Prompt { .. }));
    assert!(rx.try_recv().is_err());
    assert!(matches!(
        manager.tell_from_room(&generation, "room".into(), vec![], false, "m1"),
        Err(ManagerError::State)
    ));
    manager.cancel(&generation, turn).unwrap();
    manager.cancel(&generation, turn).unwrap();
    assert!(matches!(rx.recv().await.unwrap(), Command::Cancel { .. }));
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn permissions_are_single_submission_and_bound_to_exact_turn_and_option() {
    let shared = Arc::new(Mutex::new(State::new(ManagementProvider::Claude)));
    {
        let mut s = state(&shared);
        s.phase = Phase::Running;
        s.turn = Some("turn".into());
        let params = json!({"toolCall":{"toolCallId":"call","title":"Tool","rawInput":{}},"options":[{"optionId":"deny","name":"Reject once","kind":"reject_once"},{"optionId":"always","name":"Always allow","kind":"allow_always"}]});
        let review = s.tool_reviews.review(&params);
        s.pending.push(Permission {
            key: "permission".into(),
            id: json!(7),
            params,
            review,
            claimed: false,
            since: chrono::Utc::now(),
        });
    }
    let generation = state(&shared).generation.clone();
    let (commands, mut rx) = mpsc::channel(2);
    let manager = ManagementAgent {
        run: Some(Run {
            shared,
            commands,
            task: tokio::spawn(std::future::pending()),
            persistence: None,
        }),
        ..Default::default()
    };
    assert_eq!(
        manager.permission(&generation, "old", "permission", None),
        Err(ManagerError::Stale)
    );
    assert_eq!(
        manager.permission(&generation, "turn", "permission", Some("allow".into())),
        Err(ManagerError::Input)
    );
    manager
        .permission(&generation, "turn", "permission", Some("always".into()))
        .unwrap();
    assert_eq!(
        manager.permission(&generation, "turn", "permission", None),
        Err(ManagerError::State)
    );
    assert!(matches!(
        rx.recv().await.unwrap(),
        Command::Permission { .. }
    ));
}
