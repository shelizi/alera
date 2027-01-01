//! Whose work comes back when the program goes on by itself. What came of a
//! talk in the chat of the Bot itself stays there, so that the group chat does
//! not fill up with it. That is for order, not a secret: whatever is not known
//! for certain is posted, because no result may get lost.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The oldest are forgotten first.
const MAX_TASKS: usize = 256;

#[derive(Clone, Serialize, Deserialize)]
struct Task {
    id: String,
    private: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Ended {
    private: bool,
    /// Turns that ended since. The one it brings about comes before the next.
    turns: u8,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct BackgroundOrigin {
    /// The turn that runs read nothing but messages of the chat itself.
    private_turn: bool,
    /// They stay after they ended: a subagent that waits for another one ends
    /// as well, and goes on later under the same name.
    tasks: Vec<Task>,
    ended: Vec<Ended>,
    /// Left behind by a turn and not back yet.
    running: Vec<String>,
}

impl BackgroundOrigin {
    /// How much the program still runs beside its turns.
    pub(super) fn running(&self) -> usize {
        self.running.len()
    }

    /// The Agent was told this, at the beginning of a turn or within one.
    pub(super) fn told(&mut self, event: &Value) {
        let private = event["origin"].is_null() || event["private"] == true;
        let begins = event["joined"] != true;
        self.private_turn = private && (begins || self.private_turn);
    }

    pub(super) fn heard(&mut self, what: &Value) {
        let Some(id) = what["task"].as_str() else {
            return;
        };
        let private = self.private_turn;
        match what["state"].as_str() {
            Some("left") if !self.running.iter().any(|one| one == id) => {
                if self.running.len() == MAX_TASKS {
                    self.running.remove(0);
                }
                self.running.push(id.to_owned());
            }
            Some("back") => self.running.retain(|one| one != id),
            _ => {}
        }
        let known = self.tasks.iter_mut().find(|task| task.id == id);
        match (what["state"].as_str(), known) {
            // Whoever sent it on last gets the result.
            (Some("left"), Some(task)) => task.private = private,
            (Some("left"), None) => {
                if self.tasks.len() == MAX_TASKS {
                    self.tasks.remove(0);
                }
                let id = id.to_owned();
                self.tasks.push(Task { id, private });
            }
            (Some("back"), Some(task)) => self.ended.push(Ended {
                private: task.private,
                turns: 0,
            }),
            _ => {}
        }
    }

    /// What ended during a turn is read in it or right after it.
    pub(super) fn turn_ended(&mut self) {
        for ended in &mut self.ended {
            ended.turns += 1;
        }
        self.ended.retain(|ended| ended.turns < 2);
    }

    /// A turn of the program itself begins. Returns whether it is certainly
    /// about nothing but private work.
    pub(super) fn comes_back(&mut self) -> bool {
        let ended = std::mem::take(&mut self.ended);
        !ended.is_empty() && ended.iter().all(|ended| ended.private)
    }
}

#[cfg(test)]
#[path = "background_origin_tests.rs"]
mod tests;
