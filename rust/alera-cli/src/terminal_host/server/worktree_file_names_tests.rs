use super::*;
use git2::{Repository, Signature};
use tokio::sync::mpsc::unbounded_channel;

fn write(root: &Path, name: &str) {
    let path = root.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

fn repository(root: &Path, files: &[&str]) -> Repository {
    let repo = Repository::init(root).unwrap();
    let mut index = repo.index().unwrap();
    for name in files {
        write(root, name);
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    let who = Signature::now("A", "a@example.com").unwrap();
    let tree = index.write_tree().unwrap();
    {
        let tree = repo.find_tree(tree).unwrap();
        repo.commit(Some("HEAD"), &who, &who, "one", &tree, &[])
            .unwrap();
    }
    repo
}

#[test]
fn a_name_is_found_by_its_end_and_new_files_only_where_the_work_is() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    repository(
        root,
        &[
            "lib/main.dart",
            "a/deep/lib/main.dart",
            ".gitignore",
            "main.dart.bak",
        ],
    );
    std::fs::write(root.join(".gitignore"), "build/").unwrap();
    write(root, "lib/new.dart");
    write(root, "build/main.dart");
    // A worktree in the worktree.
    write(root, "trees/one/lib/main.dart");
    write(root, "trees/one/.git");
    let sought = ["main.dart", "lib/main.dart", "ib/main.dart", "new.dart"].map(str::to_owned);
    let found = places_of(root, &sought, true);
    assert_eq!(
        found["main.dart"],
        ["lib/main.dart", "a/deep/lib/main.dart"]
    );
    assert_eq!(found["lib/main.dart"], found["main.dart"]);
    assert!(found["ib/main.dart"].is_empty());
    assert_eq!(found["new.dart"], ["lib/new.dart"]);
    let found = places_of(root, &sought, false);
    assert_eq!(found["main.dart"].len(), 2);
    assert!(found["new.dart"].is_empty());
}

#[tokio::test]
async fn a_page_never_waits_and_hears_only_of_other_answers() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "one.txt");
    let names = FileNames::default();
    let (inbox, mut news) = unbounded_channel();
    let ask = |sought: &[&str]| names.known(root, true, sought, &inbox);
    assert!(ask(&["one.txt", "two.txt"]).is_empty());
    names.settle().await;
    tokio::time::timeout(Duration::from_secs(5), news.recv())
        .await
        .unwrap()
        .unwrap();
    let found = ask(&["one.txt", "two.txt"]);
    assert_eq!((found["one.txt"].len(), found["two.txt"].len()), (1, 0));
    // Known, so nobody looks again before it is time.
    assert!(names.lock().drives.is_empty());
    let late = || {
        names.lock().worktrees.get_mut(root).unwrap().again = Some(Instant::now());
        ask(&["one.txt"]);
    };
    write(root, "three.txt");
    late();
    names.settle().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(news.try_recv().is_err());
    write(root, "sub/one.txt");
    late();
    names.settle().await;
    tokio::time::timeout(Duration::from_secs(5), news.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ask(&["one.txt"])["one.txt"], ["one.txt", "sub/one.txt"]);
}

#[tokio::test]
async fn a_worktree_is_walked_less_often_while_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "one.txt");
    let names = FileNames::default();
    let (inbox, _news) = unbounded_channel();
    let pause = || names.lock().worktrees[root].pause;
    let look = || {
        if let Some(tree) = names.lock().worktrees.get_mut(root) {
            tree.again = Some(Instant::now());
        }
        names.known(root, true, &["one.txt"], &inbox);
    };
    look();
    names.settle().await;
    assert_eq!(pause(), AGAIN);
    look();
    names.settle().await;
    assert_eq!(pause(), AGAIN * 2);
    for _ in 0..8 {
        look();
        names.settle().await;
    }
    assert_eq!(pause(), LATEST);
    let again = names.lock().worktrees[root].again.unwrap();
    assert!(again > Instant::now() + LATEST - AGAIN);
    write(root, "sub/one.txt");
    look();
    names.settle().await;
    assert_eq!(pause(), AGAIN);
}

#[test]
fn worktrees_that_only_git_knows_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let repo = repository(&dir.path().join("main"), &["a.txt"]);
    let other = dir.path().join("other");
    repo.worktree("other", &other, None).unwrap();
    let found = linked_worktrees(&dir.path().join("main"));
    assert_eq!(found, [dunce::canonicalize(&other).unwrap()]);
    assert!(linked_worktrees(dir.path()).is_empty());
}
