use super::*;
use serde_json::json;

fn left(task: &str) -> Value {
    json!({"state":"left","task":task,"called":true})
}

fn back(task: &str) -> Value {
    json!({"state":"back","task":task})
}

/// A chat in which the user talks to the Bot alone, then to the group.
struct Talk(BackgroundOrigin);

impl Talk {
    fn begins(&mut self, private: bool) {
        let origin = if private { Value::Null } else { json!("room") };
        let event = json!({"kind":"userPrompt","origin":origin});
        self.0.told(&event, true);
    }

    fn says(&mut self, what: Value) {
        let saved = serde_json::to_vec(&self.0).unwrap();
        self.0 = serde_json::from_slice(&saved).unwrap();
        self.0.heard(&what, false);
    }

    fn turn(&mut self, private: bool, leaves: &str) {
        self.begins(private);
        if !leaves.is_empty() {
            self.says(left(leaves));
        }
        self.0.turn_ended();
    }
}

#[test]
fn work_of_the_group_chat_is_shown_also_after_a_private_talk() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(false, "a");
    talk.says(back("a"));
    assert!(!talk.0.comes_back());
    // A private talk that left nothing behind does not change that.
    talk.turn(true, "");
    talk.turn(false, "b");
    talk.says(back("b"));
    assert!(!talk.0.comes_back());
    // Without a word about where it comes from, it might be private.
    assert!(talk.0.comes_back());
}

#[test]
fn private_work_stays_private_whatever_was_said_meanwhile() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(true, "own");
    talk.turn(false, "group");
    // The private work still runs, so this may be about it.
    talk.says(back("group"));
    assert!(talk.0.comes_back());
    talk.turn(false, "second");
    talk.says(back("own"));
    assert!(talk.0.comes_back());
    // From here on nothing private is left.
    talk.says(back("second"));
    assert!(!talk.0.comes_back());

    // One that was killed only leaves the list of what runs.
    talk.turn(true, "killed");
    talk.turn(false, "third");
    talk.says(json!({"state":"running","tasks":["third"]}));
    talk.says(back("third"));
    assert!(!talk.0.comes_back());
}

#[test]
fn what_is_not_known_is_private() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(false, "");
    talk.says(back("from an earlier program"));
    assert!(talk.0.comes_back());
    let mut older: BackgroundOrigin = serde_json::from_value(json!({})).unwrap();
    assert!(older.comes_back());

    // Read during a turn of the group chat, and only known at its end.
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.begins(false);
    talk.says(left("a"));
    let private = json!({"kind":"userPrompt","joined":true});
    talk.0.told(&private, false);
    talk.says(back("a"));
    assert!(talk.0.comes_back());
}

#[test]
fn what_another_turn_has_read_does_not_make_the_next_one_private() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(true, "own");
    talk.begins(true);
    talk.says(back("own"));
    talk.0.turn_ended();
    talk.turn(false, "group");
    talk.says(back("group"));
    assert!(!talk.0.comes_back());
}

/// A task that nothing in the turn called.
fn goes_on(task: &str) -> Value {
    json!({"state":"left","task":task,"called":false})
}

#[test]
fn private_work_that_waited_for_another_agent_is_still_private() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(true, "parent");
    talk.says(goes_on("child"));
    // It waits for its own agent, which counts as an end.
    talk.says(back("parent"));
    talk.says(back("child"));
    talk.turn(false, "");
    talk.turn(false, "");
    talk.says(goes_on("parent"));
    talk.says(back("parent"));
    assert!(talk.0.comes_back());
}

#[test]
fn a_conversation_that_goes_on_shows_only_what_the_group_chat_began() {
    let mut talk = Talk(BackgroundOrigin::of_program(true));
    talk.turn(false, "");
    assert!(talk.0.comes_back());
    // The program took up work from before by itself.
    talk.says(goes_on("earlier"));
    talk.says(back("earlier"));
    assert!(talk.0.comes_back());
    talk.turn(false, "fork");
    talk.says(back("fork"));
    assert!(!talk.0.comes_back());

    let mut new = BackgroundOrigin::of_program(false);
    assert!(!new.comes_back());
}

#[test]
fn work_that_runs_is_not_forgotten_for_work_that_ended() {
    let mut talk = Talk(BackgroundOrigin::fresh());
    talk.turn(true, "server");
    for at in 0..MAX_TASKS {
        let task = format!("group {at}");
        talk.turn(false, &task);
        talk.0.heard(&back(&task), false);
    }
    assert!(talk.0.tasks.len() <= MAX_TASKS);
    assert!(talk.0.comes_back());
}
