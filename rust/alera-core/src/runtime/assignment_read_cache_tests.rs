use super::super::bot_assignment_store_tests::{id, reach, store};
use super::super::BotAssignmentState as State;
use std::time::Duration;

fn loads(counts: &[super::super::ReadCount], name: &str) -> u64 {
    counts
        .iter()
        .find(|count| count.name == name)
        .map_or(0, |count| count.reads)
}

#[tokio::test]
async fn assignments_are_read_again_only_after_a_change() {
    let (_dir, store) = store().await;
    assert!(store.open_bot_assignments().await.unwrap().is_empty());
    reach(&store, 1, 1, &[State::Running]).await;
    store.take_read_counts(Duration::ZERO);
    for _ in 0..3 {
        assert_eq!(store.open_bot_assignments().await.unwrap().len(), 1);
        assert_eq!(store.terminal_bot_assignments().await.unwrap().len(), 1);
        assert_eq!(store.bot_assignments(&id(1)).await.unwrap().len(), 1);
        assert!(store.bot_assignments(&id(2)).await.unwrap().is_empty());
    }
    let counts = store.take_read_counts(Duration::ZERO).unwrap();
    assert_eq!(loads(&counts, "assignments.open"), 1);
    assert_eq!(loads(&counts, "assignments.withTerminal"), 1);
    assert_eq!(loads(&counts, "assignments.ofBot"), 2);

    // A write that no method of the store knows of is seen as well.
    sqlx::query("UPDATE botAssignments SET title='Renamed'")
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(
        store.open_bot_assignments().await.unwrap()[0].title,
        "Renamed"
    );
    sqlx::query("DELETE FROM botAssignments")
        .execute(store.pool())
        .await
        .unwrap();
    assert!(store.open_bot_assignments().await.unwrap().is_empty());
    assert!(store.bot_assignments(&id(1)).await.unwrap().is_empty());
}

#[tokio::test]
async fn counts_wait_for_their_interval() {
    let (_dir, store) = store().await;
    store.open_bot_assignments().await.unwrap();
    assert!(store.take_read_counts(Duration::from_secs(300)).is_none());
    assert!(store.take_read_counts(Duration::ZERO).is_some());
    assert!(store.take_read_counts(Duration::ZERO).is_none());
}
