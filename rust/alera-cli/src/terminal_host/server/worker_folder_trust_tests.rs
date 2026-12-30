use super::super::bot_worker_dispatch_tests::Fixture;
use super::super::bot_worker_tracking_tests::{hook, working};
use super::*;
use crate::terminal_host::buffer::ScrollbackBuffer;

type Typed = Box<dyn FnMut() -> Option<(Vec<u8>, Vec<u8>)>>;

struct Run {
    fixture: Fixture,
    typed: Typed,
    watch: FolderTrustWatch,
    folder: String,
}

fn devin(folder: &str, trust_selected: bool) -> String {
    let (yes, no) = if trust_selected {
        ("\u{2503}", " ")
    } else {
        (" ", "\u{2503}")
    };
    format!(
        "\x1b[2J\x1b[HDo you trust the authors of this directory?\r\n\
         For security, devin.exe should not be run in directories with untrusted\r\n\
         content.\r\n{folder}\r\n{yes} 1 Yes, trust\r\n{no} 2 No, exit\r\n\
         \u{2191}\u{2193} select \u{b7} \u{21b5} confirm \u{b7} esc cancel"
    )
}

impl Run {
    async fn new() -> Self {
        let mut fixture = working("devin").await;
        let folder = fixture.dir.path().join("project");
        let folder = folder.to_string_lossy().into_owned();
        let session = fixture.actor.sessions.get_mut("recipient").unwrap();
        session.working_directory = folder.clone();
        session.agent_identity.detected = Some("devin");
        session.current_dims = (200, 24);
        session.buffer = ScrollbackBuffer::new(65536, &[]);
        let watch = FolderTrustWatch {
            assignment: "assignment".into(),
            session: "recipient".into(),
            instance: session.instance_id(),
            agent: "devin",
            step: Step::Looking,
            looks_left: LOOKS_FOR_QUESTION,
            read_to: None,
        };
        let typed = session.capture_test_input();
        Self {
            fixture,
            typed,
            watch,
            folder,
        }
    }

    fn show(&mut self, screen: &str) {
        let session = self.fixture.actor.sessions.get_mut("recipient").unwrap();
        session.append_output(screen.as_bytes());
    }

    async fn look(&mut self) -> bool {
        self.fixture
            .actor
            .look_at_folder_trust(&mut self.watch)
            .await
    }

    fn typed(&mut self) -> Option<Vec<u8>> {
        (self.typed)().map(|(bytes, _)| bytes)
    }

    async fn notes(&self) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT text FROM roomMessages WHERE author='bot' AND assignmentId='assignment'",
        )
        .fetch_all(self.fixture.actor.runtime_store.pool())
        .await
        .unwrap()
    }

    /// Looks a few times and says that nothing was typed.
    async fn stays_silent(&mut self, why: &str) {
        for _ in 0..4 {
            if !self.look().await {
                break;
            }
        }
        assert_eq!(self.typed(), None, "{why}");
        assert!(self.notes().await.is_empty(), "{why}");
    }
}

#[tokio::test]
async fn its_own_folder_is_trusted_once_and_noted() {
    let mut run = Run::new().await;
    assert!(run.look().await);
    let folder = run.folder.clone();
    run.show(&devin(&folder, true));
    assert!(run.look().await);
    assert_eq!(run.typed(), None, "the first look only remembers it");
    assert!(run.look().await);
    assert_eq!(run.typed().as_deref(), Some(&b"\r"[..]));
    // Still there: it is not pressed again, and nothing is claimed.
    assert!(run.look().await);
    assert!(run.look().await);
    assert_eq!(run.typed(), None);
    assert!(run.notes().await.is_empty());

    run.show("\x1b[2J\x1b[HWelcome");
    assert!(!run.look().await);
    let notes = run.notes().await;
    assert_eq!(notes.len(), 1);
    assert!(notes[0].contains(&folder), "{}", notes[0]);
    assert!(
        notes[0].contains(agent_display_name("devin")),
        "{}",
        notes[0]
    );
}

#[tokio::test]
async fn another_selection_is_moved_and_seen_before_enter() {
    let mut run = Run::new().await;
    let folder = run.folder.clone();
    run.show(&devin(&folder, false));
    assert!(run.look().await);
    assert!(run.look().await);
    assert_eq!(run.typed().as_deref(), Some(&b"\x1b[A"[..]));
    // The key had no effect yet, so Enter would leave the program.
    assert!(run.look().await);
    assert!(run.look().await);
    assert_eq!(run.typed(), None);
    run.show(&devin(&folder, true));
    assert!(run.look().await);
    assert_eq!(run.typed(), None);
    assert!(run.look().await);
    assert_eq!(run.typed().as_deref(), Some(&b"\r"[..]));
}

#[tokio::test]
async fn any_other_folder_stays_with_the_user() {
    for change in ["parent", "child", "sibling", "cut"] {
        let mut run = Run::new().await;
        let base = run.fixture.dir.path().to_path_buf();
        let folder = match change {
            "parent" => base.to_string_lossy().into_owned(),
            "child" => base.join("project").join("sub").display().to_string(),
            "sibling" => base.join("project2").display().to_string(),
            _ => format!("\u{2026}{}", &run.folder[run.folder.len() - 8..]),
        };
        run.show(&devin(&folder, true));
        run.stays_silent(change).await;
    }
}

#[tokio::test]
async fn doubts_about_the_work_the_process_or_the_screen_stay_with_the_user() {
    for doubt in [
        "ended",
        "moved",
        "process",
        "other agent",
        "restarted",
        "extra",
        "blocked",
    ] {
        let mut run = Run::new().await;
        let mut screen = devin(&run.folder, true);
        let elsewhere = run.fixture.dir.path().to_string_lossy().into_owned();
        let actor = &mut run.fixture.actor;
        let session = actor.sessions.get_mut("recipient").unwrap();
        match doubt {
            "moved" => session.working_directory = elsewhere,
            // Only the shell runs, so the screen may be its launch line.
            "process" => session.agent_identity.detected = None,
            "other agent" => run.watch.agent = "claude",
            "restarted" => run.watch.instance += 1,
            "extra" => screen.push_str("\r\nAlso allow all commands"),
            "blocked" => screen.push_str("\x1b]7501;state=blocked:kind=permission\x07"),
            _ => {
                sqlx::query("UPDATE botAssignments SET state='stopped'")
                    .execute(actor.runtime_store.pool())
                    .await
                    .unwrap();
            }
        }
        run.show(&screen);
        run.stays_silent(doubt).await;
    }
}

#[tokio::test]
async fn a_choice_of_the_user_or_a_changed_screen_is_left_alone() {
    let mut run = Run::new().await;
    let folder = run.folder.clone();
    run.show(&devin(&folder, true));
    assert!(run.look().await);
    // The user went to the other option.
    run.show(&devin(&folder, false));
    assert!(!run.look().await);
    assert_eq!(run.typed(), None);

    let mut run = Run::new().await;
    let folder = run.folder.clone();
    run.show(&devin(&folder, true));
    assert!(run.look().await);
    run.show("\x1b[2J\x1b[HRun this command?\r\n\u{2503} 1 Yes, trust\r\n  2 No, exit");
    run.stays_silent("another question").await;
}

#[tokio::test]
async fn an_agent_that_reports_is_past_its_question() {
    let mut run = Run::new().await;
    let folder = run.folder.clone();
    run.fixture
        .actor
        .runtime_store
        .set_metadata("settings.agents.agentStatusHooks", r#"{"devin":true}"#)
        .await
        .unwrap();
    hook(
        &mut run.fixture,
        "devin",
        "conversation",
        "UserPromptSubmit",
        "",
    )
    .await;
    assert!(run.fixture.actor.agent_presence.get("recipient").is_some());
    run.show(&devin(&folder, true));
    run.stays_silent("a working agent").await;
}

#[tokio::test]
async fn a_launch_is_watched_once_and_only_for_known_questions() {
    let mut run = Run::new().await;
    let actor = &mut run.fixture.actor;
    actor.watch_worker_folder_trust("assignment", "recipient", "codex");
    assert!(
        !actor.sessions["recipient"]
            .agent_identity
            .folder_trust_watched
    );
    actor.watch_worker_folder_trust("assignment", "recipient", "devin");
    assert!(
        actor.sessions["recipient"]
            .agent_identity
            .folder_trust_watched
    );
}

#[test]
fn the_note_names_agent_and_folder_in_every_language() {
    let mut seen = std::collections::HashSet::new();
    for language in [
        "english",
        "traditionalChinese",
        "simplifiedChinese",
        "japanese",
    ] {
        let note = trusted_folder_note(language, "Devin", "/wt/a");
        assert!(note.contains("Devin") && note.contains("/wt/a"), "{note}");
        assert!(seen.insert(note));
    }
}
