use super::*;

/// Explicit live test: creates a synthetic conversation in a private
/// directory and database. Recreates the Host's management owner and
/// opens the database again; never grants ACP permission or enables MCP.
#[tokio::test]
#[ignore = "uses installed Devin account for isolated prompt and persisted Host owner restart acceptance"]
async fn acp_live_devin_persisted_owner_restart() {
    async fn ready(owner: &ManagementAgent, id: &str) -> Value {
        timeout(Duration::from_secs(90), async {
            loop {
                let status = owner.named_status(id).expect("missing management run");
                let phase = status["phase"].as_str().unwrap_or_default();
                assert!(
                    !matches!(phase, "failed" | "stopped"),
                    "adapter did not become ready"
                );
                if phase == "ready" {
                    return status;
                }
                assert_eq!(
                    status["permissions"].as_array().map(Vec::len),
                    Some(0),
                    "diagnostic requested unexpected permission"
                );
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("management run readiness deadline")
    }

    fn text_chunks(
        owner: &ManagementAgent,
        generation: &str,
        replay: bool,
        kind: &str,
    ) -> String {
        let run = owner
            .exact(generation)
            .expect("missing management generation");
        let s = state(&run.shared);
        let mut text = String::new();
        for item in &s.events {
            let event = &item.value;
            if event["kind"] == "update"
                && (event["replay"] == true) == replay
                && event["update"]["sessionUpdate"] == kind
                && event["update"]["content"]["type"] == "text"
            {
                if let Some(chunk) = event["update"]["content"]["text"].as_str() {
                    text.push_str(chunk);
                    assert!(text.len() <= 16 * 1024, "diagnostic reply exceeded bound");
                }
            }
        }
        text
    }

    fn completed(owner: &ManagementAgent, generation: &str, turn: &str) -> bool {
        let run = owner
            .exact(generation)
            .expect("missing management generation");
        state(&run.shared).events.iter().any(|item| {
            item.value["kind"] == "promptFinished"
                && item.value["turnId"] == turn
                && item.value["stopReason"] == "end_turn"
        })
    }

    async fn shutdown(owner: &mut ManagementAgent, generation: &str) {
        let shared = owner.exact(generation).unwrap().shared.clone();
        owner.shutdown().await;
        let s = state(&shared);
        assert_eq!(s.phase, Phase::Stopped);
        assert_eq!(s.shutdown_outcome, Some("graceful"));
        assert!(!s.history_error);
        assert_eq!(s.saved_cursor, s.cursor);
    }

    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("runtime");
    let cwd = root.path().join("adapter");
    std::fs::create_dir(&cwd).unwrap();
    let provider = ManagementProvider::Devin;
    let executable = resolve_preset(provider, None, &std::env::var_os("PATH").unwrap()).expect("Devin adapter unavailable");
    let id = uuid::Uuid::new_v4().to_string();
    let nonce = format!("ALERA-DIAGNOSTIC-{}", uuid::Uuid::new_v4().simple());

    let store = RuntimeStore::open_for_test(&db).await.unwrap();
    let record = store
        .create_management_session(&id, provider, "Restart diagnostic", false)
        .await
        .unwrap();
    let mut first = ManagementAgent::default();
    first
        .start_named(
            &record,
            store.clone(),
            Some(executable.clone()),
            cwd.clone(),
            || {},
        )
        .unwrap();
    let status = ready(&first, &id).await;
    let first_generation = status["generation"].as_str().unwrap().to_owned();
    let native_id = status["sessionId"].as_str().unwrap().to_owned();
    assert!(status["loadSession"] == true);
    let turn = first.prompt(&first_generation, format!(
        "This is an isolated memory diagnostic. Remember the exact token {nonce}. Use no tools. Reply only with the token, without explanation."
    )).unwrap()["turnId"].as_str().unwrap().to_owned();
    ready(&first, &id).await;
    assert!(
        completed(&first, &first_generation, &turn),
        "first prompt did not complete"
    );
    assert!(
        text_chunks(&first, &first_generation, false, "agent_message_chunk").trim() == nonce,
        "initial reply did not match diagnostic token"
    );
    shutdown(&mut first, &first_generation).await;
    drop(first);
    drop(store);

    let reopened = RuntimeStore::open(&db).await.unwrap();
    let saved = reopened
        .management_session(&id)
        .await
        .unwrap()
        .expect("missing saved session");
    assert!(saved.native_session_id.as_deref() == Some(native_id.as_str()));
    assert!(saved.last_generation.as_deref() == Some(first_generation.as_str()));
    let history = reopened.management_history_page(&id, 0, 128).await.unwrap();
    assert!(
        history["items"].as_array().unwrap().iter().any(|item| {
            item["event"]["kind"] == "userPrompt"
                && item["event"]["text"]
                    .as_str()
                    .is_some_and(|text| text.contains(&nonce))
        }),
        "missing persisted first prompt"
    );
    println!(
        "MANAGEMENT_ACP_RESTART firstPrompt=true firstGraceful=true historyPersisted=true"
    );

    let mut second = ManagementAgent::default();
    second
        .start_named(&saved, reopened.clone(), Some(executable), cwd, || {})
        .unwrap();
    let status = ready(&second, &id).await;
    let generation = status["generation"].as_str().unwrap().to_owned();
    assert!(generation != first_generation);
    assert!(status["sessionId"].as_str() == Some(native_id.as_str()));
    assert!(second.prompt(&first_generation, "stale".into()).is_err());
    assert!(
        text_chunks(&second, &generation, true, "user_message_chunk").contains(&nonce),
        "original prompt not replayed"
    );
    assert!(
        text_chunks(&second, &generation, true, "agent_message_chunk").contains(&nonce),
        "original reply not replayed"
    );
    let turn = second.prompt(&generation,
        "Return only the exact token from my previous diagnostic message. Use no tools and no explanation.".into()
    ).unwrap()["turnId"].as_str().unwrap().to_owned();
    ready(&second, &id).await;
    assert!(
        completed(&second, &generation, &turn),
        "recall prompt did not complete"
    );
    assert!(
        text_chunks(&second, &generation, false, "agent_message_chunk").trim() == nonce,
        "resumed reply did not recall the token"
    );
    shutdown(&mut second, &generation).await;
    let records = reopened.list_management_sessions(true).await.unwrap();
    assert_eq!(records.len(), 1);
    assert!(records[0].native_session_id.as_deref() == Some(native_id.as_str()));
    let page = reopened.management_history_page(&id, 0, 128).await.unwrap();
    let items = page["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .filter(|item| item["event"]["kind"] == "userPrompt")
            .count(),
        2
    );
    assert!(!items.iter().any(|item| item["event"]["replay"] == true));
    println!("MANAGEMENT_ACP_RESTART sameNativeId=true newGeneration=true replayVerified=true recallExact=true secondGraceful=true replayNotDuplicated=true");
}
