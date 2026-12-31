use super::super::bot_assignment_store_tests::{id, reach, start, store};
use super::super::*;
use BotAssignmentState as State;

async fn tab(store: &RuntimeStore, id: &str) {
    store
        .upsert_workspace_tab(WorkspaceTabRecord {
            id: id.into(),
            workspace_id: "workspace".into(),
            kind: "terminal".into(),
            title: "Agent".into(),
            created_at: start(),
            updated_at: start(),
            payload: serde_json::json!({}),
        })
        .await
        .unwrap();
}

fn turn(tab: &str, at: i64) -> FinishedAgentTurn {
    FinishedAgentTurn {
        tab_id: tab.into(),
        session_id: format!("session-{tab}"),
        agent_type: "claude".into(),
        finished_at: at,
        interrupted: false,
        preview: "Done".into(),
    }
}

async fn only(store: &RuntimeStore) -> AgentActivity {
    let mut all = store.agent_activity().await.unwrap();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn unread(item: &AgentActivity) -> bool {
    item.read_at < item.finished_at
}

#[tokio::test]
async fn a_turn_is_unread_until_seen_and_a_newer_one_is_again() {
    let (dir, store) = store().await;
    tab(&store, "a").await;
    assert!(store
        .record_finished_agent_turn(&turn("a", 100))
        .await
        .unwrap());
    assert!(!store
        .record_finished_agent_turn(&turn("a", 100))
        .await
        .unwrap());
    // An older turn that arrives late changes nothing.
    assert!(!store
        .record_finished_agent_turn(&turn("a", 50))
        .await
        .unwrap());
    assert!(unread(&only(&store).await));

    let mark = |mark, at| {
        let store = &store;
        async move {
            let turns = [("a".to_owned(), at)];
            store.mark_agent_activity(mark, &turns).await.unwrap().len()
        }
    };
    assert_eq!(mark(AgentActivityMark::Read, 100).await, 1);
    assert_eq!(mark(AgentActivityMark::Read, 90).await, 0);
    assert!(!unread(&only(&store).await));
    assert_eq!(mark(AgentActivityMark::Unread, 90).await, 0);
    assert_eq!(mark(AgentActivityMark::Unread, 100).await, 1);
    assert!(unread(&only(&store).await));

    // A time ahead of the turn must not hide the next one.
    assert_eq!(mark(AgentActivityMark::Cleared, 999).await, 1);
    let cleared = only(&store).await;
    assert_eq!((cleared.cleared_at, cleared.read_at), (100, 100));
    store
        .record_finished_agent_turn(&turn("a", 200))
        .await
        .unwrap();
    drop(store);
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    let next = only(&store).await;
    assert!(unread(&next) && next.cleared_at < next.finished_at);
}

#[tokio::test]
async fn what_the_user_stopped_or_a_bot_gave_out_is_no_news() {
    let (_dir, store) = store().await;
    tab(&store, "a").await;
    let mut stopped = turn("a", 100);
    stopped.interrupted = true;
    store.record_finished_agent_turn(&stopped).await.unwrap();
    assert!(!unread(&only(&store).await));

    for (bot, expected) in [(id(1), false), ("user".to_owned(), true)] {
        let n = if expected { 2 } else { 1 };
        let work = reach(&store, 1, n, &[State::Running]).await;
        let name = format!("work-{n}");
        tab(&store, &name).await;
        sqlx::query("UPDATE botAssignments SET botId=?,tabId=?,sessionId=? WHERE id=?")
            .bind(bot)
            .bind(&name)
            .bind(format!("session-{name}"))
            .bind(&work.id)
            .execute(store.pool())
            .await
            .unwrap();
        store
            .record_finished_agent_turn(&turn(&name, 100))
            .await
            .unwrap();
        let all = store.agent_activity().await.unwrap();
        let item = all.iter().find(|item| item.tab_id == name).unwrap();
        assert!(item.assigned);
        assert_eq!(unread(item), expected);
    }
}

#[tokio::test]
async fn activity_belongs_to_a_stored_tab_and_goes_with_it() {
    let (_dir, store) = store().await;
    assert!(!store
        .record_finished_agent_turn(&turn("unknown", 100))
        .await
        .unwrap());
    tab(&store, "a").await;
    store
        .record_finished_agent_turn(&turn("a", 100))
        .await
        .unwrap();
    // Saving the tab again must not count as removing it.
    tab(&store, "a").await;
    only(&store).await;
    store
        .remove_workspace_tabs_for_workspace("workspace")
        .await
        .unwrap();
    assert!(store.agent_activity().await.unwrap().is_empty());
}
