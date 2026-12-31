use super::*;
use alera_core::runtime::RoomChangedFile;

struct Folders {
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for name in ["work", "received", "outside"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        Self { dir }
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn sources(&self, report: &str, changed: &[&str]) -> Sources {
        let files = changed.iter().map(|path| RoomChangedFile {
            path: (*path).to_owned(),
            added: 1,
            removed: 0,
        });
        let changes = RoomChanges {
            files: files.collect(),
            more: 0,
            shared: false,
        };
        Sources {
            assignment: "work-1".into(),
            worktree: self.dir.path().join("work"),
            received: self.dir.path().join("received"),
            reports: vec![("report".into(), report.into())],
            changes: HashMap::from([("report".into(), changes)]),
            stored: Prints::of_worktree(&self.dir.path().join("work")),
        }
    }
}

fn of<'a>(listing: &'a Listing, path: &str) -> Option<&'a Entry> {
    listing.files.iter().find(|entry| entry.path == path)
}

#[test]
fn only_files_of_the_work_are_listed() {
    let folders = Folders::new();
    folders.write("work/out/result.txt", "done");
    folders.write("work/notes.md", "notes");
    let sent = folders.write("received/input.csv", "a,b");
    let outside = folders.write("outside/private.txt", "private");
    let report = format!(
        "See out/result.txt, `notes.md`, {} and {}. Not ../outside/private.txt.",
        sent.display(),
        outside.display()
    );
    let found = listing(&folders.sources(&report, &[]));
    let mut paths: Vec<&str> = found.files.iter().map(|it| it.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["input.csv", "notes.md", "out/result.txt"]);
    assert!(found
        .files
        .iter()
        .all(|it| !it.changed && it.problem.is_none()));
}

#[test]
fn a_secret_is_named_but_neither_read_nor_compared() {
    let folders = Folders::new();
    for name in ["work/.env", "work/server.pem", "work/plain.txt"] {
        folders.write(name, "key=1");
    }
    let changed = [".env", "gone/id_rsa", "plain.txt"];
    let found = listing(&folders.sources("Also server.pem.", &changed));
    for path in [".env", "server.pem", "gone/id_rsa"] {
        let entry = of(&found, path).unwrap();
        assert_eq!(entry.problem, Some("secret_file"), "{path}");
        assert!(entry.file.is_none() && entry.diff.is_none(), "{path}");
        assert_eq!(part(entry, 0, true), Err("secret_file"), "{path}");
    }
    assert!(of(&found, "plain.txt").unwrap().diff.is_some());
}

#[test]
fn a_stream_name_or_a_way_up_is_no_path() {
    let folders = Folders::new();
    folders.write("outside/private.txt", "private");
    let changed = ["../outside/private.txt", "server.pem::$DATA"];
    let found = listing(&folders.sources("", &changed));
    assert!(found.files.is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_worktree_gives_nothing() {
    let folders = Folders::new();
    folders.write("outside/private.txt", "private");
    let work = folders.dir.path().join("work");
    std::os::unix::fs::symlink(folders.dir.path().join("outside"), work.join("shortcut")).unwrap();
    linked_gives_nothing(&folders);
}

/// A junction needs no rights, unlike a symbolic link.
#[cfg(windows)]
#[test]
fn a_junction_out_of_the_worktree_gives_nothing() {
    let folders = Folders::new();
    folders.write("outside/private.txt", "private");
    let link = folders.dir.path().join("work").join("shortcut");
    let made = alera_core::child_process::windowless_command("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(folders.dir.path().join("outside"))
        .output()
        .unwrap();
    assert!(made.status.success());
    linked_gives_nothing(&folders);
}

fn linked_gives_nothing(folders: &Folders) {
    let changed = ["shortcut/private.txt"];
    let found = listing(&folders.sources("Look at shortcut/private.txt.", &changed));
    let entry = of(&found, "shortcut/private.txt").unwrap();
    assert_eq!(entry.problem, Some("invalid_path"));
    assert!(entry.file.is_none() && entry.diff.is_none());
    assert_eq!(found.files.len(), 1);
}

#[test]
fn another_content_is_another_entry_and_parts_make_the_file() {
    let folders = Folders::new();
    let path = folders.write("work/result.txt", "one");
    let sources = folders.sources("", &["result.txt"]);
    let first = listing(&sources);
    let entry = of(&first, "result.txt").unwrap();
    let told = part(entry, 0, true).unwrap();
    assert_eq!(told["data"], "b25l");
    assert_eq!(told["sha256"], hex::encode(Sha256::digest(b"one")));
    assert_eq!(part(entry, 2, false).unwrap()["data"], "ZQ==");
    assert_eq!(part(entry, 3, false), Err("invalid_request"));

    std::fs::write(path, "longer").unwrap();
    assert_ne!(of(&listing(&sources), "result.txt").unwrap().id, entry.id);
}

#[test]
fn a_secret_stays_one_under_another_name() {
    let folders = Folders::new();
    let secret = "DATABASE_URL=postgres://user:pw@db.internal/app\n";
    let original = folders.write("work/.env", secret);
    let mut sources = folders.sources("", &["review.txt", "copy.txt", "plain.txt"]);
    std::fs::rename(&original, folders.dir.path().join("work/review.txt")).unwrap();
    folders.write("work/plain.txt", "nothing to hide here\n");
    // Made while the work ran, and copied while the original is still there.
    let later = "SESSION_SEED=abcdefghijklmnopqrstuvwxyz012345\n";
    folders.write("work/later.env", later);
    folders.write("work/copy.txt", &format!("# mine\n{later}"));
    let found = listing(&sources);
    for path in ["review.txt", "copy.txt"] {
        let entry = of(&found, path).unwrap();
        assert_eq!(entry.problem, Some("secret_file"), "{path}");
        assert!(entry.file.is_none() && entry.diff.is_none(), "{path}");
    }
    assert!(of(&found, "plain.txt").unwrap().file.is_some());

    sources.worktree = folders.dir.path().join("work");
    let guard = Guard::new(&sources.stored, &sources.worktree);
    assert!(guard.refuses_difference(&format!("@@ -1 +0,0 @@\n-{secret}")));
    assert!(!guard.refuses_difference("@@ -1 +1 @@\n+nothing to hide here\n"));
}

#[test]
fn a_key_in_an_ordinary_file_holds_it_back() {
    let folders = Folders::new();
    let key = format!("AKIA{}", "A1".repeat(8));
    folders.write("work/notes.md", &format!("id: {key}\n"));
    let found = listing(&folders.sources("See notes.md.", &[]));
    assert_eq!(of(&found, "notes.md").unwrap().problem, Some("secret_file"));
}
