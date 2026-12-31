use super::SharedScans;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

/// A scan that counts itself and ends when it is let go.
fn held(
    count: &Arc<AtomicUsize>,
) -> (
    impl FnOnce() -> usize + Send + 'static,
    impl FnOnce() + 'static,
) {
    let (release, gate) = channel::<()>();
    let count = count.clone();
    let scan = move || wait_and_count(gate, &count);
    (scan, move || {
        let _ = release.send(());
    })
}

fn wait_and_count(gate: Receiver<()>, count: &AtomicUsize) -> usize {
    let _ = gate.recv();
    count.fetch_add(1, Ordering::SeqCst) + 1
}

#[tokio::test]
async fn four_who_ask_at_once_are_served_by_one_scan() {
    let scans = SharedScans::<&str, usize>::default();
    let count = Arc::new(AtomicUsize::new(0));
    let mut waiting = Vec::new();
    let mut releases = Vec::new();
    for _ in 0..4 {
        let (scan, release) = held(&count);
        waiting.push(scans.join("worktree", scan));
        releases.push(release);
    }
    releases.into_iter().for_each(|release| release());
    for result in waiting {
        assert_eq!(result.await, Some(1));
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);

    // Nothing is kept, so the next one looks again.
    let (scan, release) = held(&count);
    let again = scans.join("worktree", scan);
    release();
    assert_eq!(again.await, Some(2));
}

#[tokio::test]
async fn the_others_wait_on_when_the_first_one_gives_up() {
    let scans = SharedScans::<&str, usize>::default();
    let count = Arc::new(AtomicUsize::new(0));
    let (scan, release) = held(&count);
    let first = scans.join("worktree", scan);
    let second = scans.join("worktree", || unreachable!("one runs already"));
    drop(first);
    release();
    assert_eq!(second.await, Some(1));
}

#[tokio::test]
async fn another_key_has_a_scan_of_its_own() {
    let scans = SharedScans::<&str, usize>::default();
    let one = scans.join("one", || 1);
    let two = scans.join("two", || 2);
    assert_eq!((one.await, two.await), (Some(1), Some(2)));
}

#[tokio::test]
async fn a_scan_that_broke_off_is_not_waited_for_again() {
    let scans = SharedScans::<&str, usize>::default();
    let broken = scans.join("worktree", || panic!("the disk is gone"));
    assert_eq!(broken.await, None);
    assert_eq!(scans.join("worktree", || 3).await, Some(3));
}
