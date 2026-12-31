use super::*;

#[test]
fn management_tools_reach_the_host_from_every_chat_folder() {
    let runtime = Path::new("runtime");
    for folder in ["management-agent-x", "bots/some-bot"] {
        let mut s = State::new(ManagementProvider::Devin);
        s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
        let shared = Arc::new(Mutex::new(s));
        let servers =
            management_mcp_servers(&shared, &runtime.join(folder), ManagementProvider::Devin)
                .unwrap();
        assert_eq!(servers[0].args[2], "runtime", "{folder}");
    }
}

#[tokio::test]
async fn management_stop_revokes_immediately_and_queues_graceful_stop_once() {
    let mut s = State::new(ManagementProvider::Devin);
    s.phase = Phase::Ready;
    s.mcp_token = Some(zeroize::Zeroizing::new("a".repeat(64)));
    let shared = Arc::new(Mutex::new(s));
    let (commands, mut rx) = mpsc::channel(2);
    let run = Run {
        shared: shared.clone(),
        commands,
        task: tokio::spawn(std::future::pending()),
        persistence: None,
    };
    run.request_stop();
    run.request_stop();
    assert!(matches!(rx.recv().await.unwrap(), Command::Stop));
    assert!(rx.try_recv().is_err());
    let s = state(&shared);
    assert_eq!(s.phase, Phase::Stopping);
    assert_eq!(s.shutdown_outcome, Some("pending"));
    assert!(s.mcp_token.is_none());
    assert!(!run.task.is_finished());
}
