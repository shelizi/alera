use super::*;
use serde_json::json;

fn left(task: &str) -> Value {
    json!({"state":"left","task":task})
}

fn back(task: &str) -> Value {
    json!({"state":"back","task":task})
}

/// A chat in which the user talks to the Bot alone, and one of the group.
#[derive(Default)]
struct Talk(BackgroundOrigin);

impl Talk {
    fn reads(&mut self, private: bool, joined: bool) {
        let origin = if private { Value::Null } else { json!("room") };
        self.0
            .told(&json!({"kind":"userPrompt","origin":origin,"joined":joined}));
    }

    fn says(&mut self, what: Value) {
        let saved = serde_json::to_vec(&self.0).unwrap();
        self.0 = serde_json::from_slice(&saved).unwrap();
        self.0.heard(&what);
    }

    fn turn(&mut self, private: bool, leaves: &str) {
        self.reads(private, false);
        if !leaves.is_empty() {
            self.says(left(leaves));
        }
        self.0.turn_ended();
    }
}

#[test]
fn only_what_a_private_talk_began_stays_in_its_chat() {
    let mut talk = Talk::default();
    talk.turn(true, "own");
    talk.turn(false, "group");
    // Private work that still runs keeps nothing back.
    talk.says(back("group"));
    assert!(!talk.0.comes_back());
    // Messages in between do not change whose it is.
    talk.turn(false, "");
    talk.says(back("own"));
    assert!(talk.0.comes_back());
    // Both at once: the result of the group chat must not get lost.
    talk.turn(true, "own");
    talk.says(back("own"));
    talk.says(back("group"));
    assert!(!talk.0.comes_back());
}

#[test]
fn what_is_not_known_is_posted() {
    let mut talk = Talk::default();
    assert!(!talk.0.comes_back());
    talk.turn(true, "");
    assert!(!talk.0.comes_back());
    talk.says(back("from an earlier program"));
    assert!(!talk.0.comes_back());
    let mut older: BackgroundOrigin = serde_json::from_value(json!({})).unwrap();
    assert!(!older.comes_back());

    // A turn that read messages of both.
    for first in [true, false] {
        talk.reads(first, false);
        talk.reads(!first, true);
        talk.says(left("mixed"));
        talk.0.turn_ended();
        talk.says(back("mixed"));
        assert!(!talk.0.comes_back());
    }
}

#[test]
fn private_work_that_waited_for_another_agent_is_still_private() {
    let mut talk = Talk::default();
    talk.turn(true, "parent");
    // It waits for its own agent, which counts as an end.
    talk.says(back("parent"));
    talk.says(back("child"));
    talk.turn(false, "");
    talk.turn(false, "");
    talk.says(back("parent"));
    assert!(talk.0.comes_back());
}

#[test]
fn what_another_turn_has_read_says_nothing_about_the_next_one() {
    let mut talk = Talk::default();
    talk.turn(true, "own");
    talk.reads(true, false);
    talk.says(back("own"));
    talk.0.turn_ended();
    talk.turn(false, "");
    assert!(!talk.0.comes_back());
}
