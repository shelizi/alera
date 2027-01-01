use super::super::room_delivery_tests::{page, post, room};
use super::*;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use tokio::sync::mpsc::unbounded_channel;

#[cfg(windows)]
const DEAD: &str = "Z:\\\\gone\\\\shot.png";
#[cfg(not(windows))]
const DEAD: &str = "/mnt/gone/shot.png";

/// Never answers for `DEAD` until the test ends, and counts how often it asked.
fn stuck() -> (FileLooks, Arc<AtomicUsize>, std::sync::mpsc::Sender<()>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let (count, wait) = (asked.clone(), Mutex::new(wait));
    let looks = FileLooks::new(move |path| {
        if drive(path) != drive(Path::new(DEAD)) {
            return look_at(path);
        }
        count.fetch_add(1, SeqCst);
        let _ = wait.lock().unwrap().recv();
        None
    });
    (looks, asked, release)
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..1000 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it did not happen");
}

#[tokio::test]
async fn a_drive_that_does_not_answer_holds_back_neither_the_chat_nor_other_files() {
    let mut fixture = room().await;
    let (looks, asked, _release) = stuck();
    fixture.actor.rooms.files = looks.clone();
    let (inbox, mut commands) = unbounded_channel();
    fixture.actor.inbox = inbox;
    let dir = tempfile::tempdir().unwrap();
    let there = dir.path().join("notes.txt");
    std::fs::write(&there, "hello").unwrap();
    let words = format!("See {DEAD}, {DEAD}.png and {}", there.display());
    post(&mut fixture, &words, json!({"note":true})).await.unwrap();

    until(|| asked.load(SeqCst) == 1).await;
    // The apps are told, and the next page has what is there.
    let found = async {
        while !matches!(commands.recv().await, Some(ServerCommand::RoomFilesFound)) {}
    };
    tokio::time::timeout(Duration::from_secs(5), found).await.unwrap();
    let begun = Instant::now();
    for _ in 0..20 {
        let shown = page(&mut fixture).await;
        let files = shown["messages"][0]["namedFiles"].as_array().unwrap().clone();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0]["name"], "notes.txt");
    }
    // Waiting for the drive only a second each time would take longer.
    assert!(begun.elapsed() < Duration::from_secs(20));
    // One thread, one question, however often the page is read.
    assert_eq!(asked.load(SeqCst), 1);
    assert_eq!(looks.lock().drives.len(), 1);
}

#[tokio::test]
async fn a_file_that_comes_or_goes_is_told_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    let looks = FileLooks::default();
    let (inbox, mut commands) = unbounded_channel();
    let mut ask = async |old: bool| {
        if old {
            for known in looks.lock().known.values_mut() {
                known.again = Some(Instant::now());
            }
        }
        let known = looks.known([path.as_path()].into_iter(), &inbox).len();
        looks.settle().await;
        // The thread tells right after it is through.
        tokio::time::sleep(Duration::from_millis(50)).await;
        (known, commands.try_recv().is_ok())
    };
    assert_eq!(ask(false).await, (0, false));
    std::fs::write(&path, "hello").unwrap();
    assert_eq!(ask(false).await, (0, false));
    assert_eq!(ask(true).await, (0, true));
    assert_eq!(ask(true).await, (1, false));
    std::fs::remove_file(&path).unwrap();
    assert_eq!(ask(true).await, (1, true));
    assert_eq!(ask(false).await, (0, false));
}

#[tokio::test]
async fn reading_from_a_drive_that_does_not_answer_takes_few_threads() {
    let looks = FileLooks::default();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let (wait, running) = (Arc::new(Mutex::new(wait)), Arc::new(AtomicUsize::new(0)));
    for _ in 0..READERS + 3 {
        let (wait, running) = (wait.clone(), running.clone());
        let work = move || {
            running.fetch_add(1, SeqCst);
            let _ = wait.lock().unwrap().recv();
        };
        let read = looks.read(Path::new(DEAD), Duration::from_millis(30), work);
        assert!(read.await.is_none());
    }
    assert_eq!(running.load(SeqCst), READERS);
    let other = std::env::temp_dir();
    let read = looks.read(&other, Duration::from_secs(5), || 7).await;
    assert_eq!(read, Some(7));
    drop(release);
}

#[tokio::test]
async fn a_path_that_stays_as_it_was_is_looked_at_less_often() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    let looks = FileLooks::default();
    let (inbox, _commands) = unbounded_channel();
    let pause_after_a_look = async || {
        for known in looks.lock().known.values_mut() {
            known.again = Some(Instant::now());
        }
        looks.known([path.as_path()].into_iter(), &inbox);
        looks.settle().await;
        looks.lock().known[&path].pause
    };
    assert_eq!(pause_after_a_look().await, AGAIN);
    assert_eq!(pause_after_a_look().await, AGAIN * 2);
    assert_eq!(pause_after_a_look().await, AGAIN * 4);
    // A missing file may be written any moment.
    assert_eq!(pause_after_a_look().await, MISSING_LATEST);
    assert_eq!(pause_after_a_look().await, MISSING_LATEST);
    std::fs::write(&path, "hello").unwrap();
    assert_eq!(pause_after_a_look().await, AGAIN);
    for _ in 0..8 {
        pause_after_a_look().await;
    }
    assert_eq!(pause_after_a_look().await, LATEST);
}
