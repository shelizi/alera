//! Whose work comes back when the program goes on by itself. What came of a
//! talk in the chat of the Bot itself must never reach the group chat, so
//! whatever is not known for certain counts as private.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Those that ended are forgotten first. One that is not known is private.
const MAX_TASKS: usize = 256;

#[derive(Clone, Serialize, Deserialize)]
struct Task {
    id: String,
    private: bool,
    runs: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Ended {
    private: bool,
    /// Turns that ended since. The one it brings about comes before the next.
    turns: u8,
}

/// The default is for a conversation from before this was written down.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct BackgroundOrigin {
    /// Nobody wrote in the chat itself since the program started.
    only_group: bool,
    /// The turn that runs read something private.
    private_turn: bool,
    tasks: Vec<Task>,
    ended: Vec<Ended>,
}

impl BackgroundOrigin {
    pub(super) fn fresh() -> Self {
        Self {
            only_group: true,
            ..Self::default()
        }
    }

    /// A conversation that goes on may bring back work of an earlier program,
    /// and nobody knows whose that was.
    pub(super) fn of_program(resumes: bool) -> Self {
        if resumes {
            Self::default()
        } else {
            Self::fresh()
        }
    }

    /// The Agent was told this, at the beginning of a turn or within one.
    /// `at_once` when it says so before it goes on.
    pub(super) fn told(&mut self, event: &Value, at_once: bool) {
        let private = event["origin"].is_null() || event["private"] == true;
        if private {
            self.only_group = false;
        }
        let begins = event["joined"] != true;
        if private && !begins && !at_once {
            // Any of them may have been started because of it.
            self.tasks.iter_mut().for_each(|task| task.private = true);
        }
        self.private_turn = private || !begins && self.private_turn;
    }

    /// `unsure`: the turn that runs may be another than it seems.
    pub(super) fn heard(&mut self, what: &Value, unsure: bool) {
        match what["state"].as_str() {
            Some("left") => {
                let Some(id) = what["task"].as_str() else {
                    return;
                };
                let mut private = self.private_turn || unsure && !self.only_group;
                if what["called"] != true {
                    // Another task may have started it.
                    private |= self.tasks.iter().any(|task| task.runs && task.private);
                }
                if let Some(known) = self.tasks.iter_mut().find(|task| task.id == id) {
                    known.private |= private;
                    known.runs = true;
                    return;
                }
                private |= what["called"] != true && !self.only_group;
                if self.tasks.len() == MAX_TASKS {
                    let over = self.tasks.iter().position(|task| !task.runs);
                    self.tasks.remove(over.unwrap_or(0));
                }
                self.tasks.push(Task {
                    id: id.to_owned(),
                    private,
                    runs: true,
                });
            }
            Some("back") => {
                let mut tasks = self.tasks.iter_mut();
                let known = tasks.find(|task| what["task"] == task.id.as_str());
                let private = known.is_none_or(|task| {
                    // It stays known: a subagent that waits for another one
                    // says this too, and starts again under the same name.
                    task.runs = false;
                    task.private
                });
                self.ended.push(Ended { private, turns: 0 });
            }
            // Its end is told as well, but one that was killed only leaves here.
            Some("running") => {
                let Some(running) = what["tasks"].as_array() else {
                    return;
                };
                for task in &mut self.tasks {
                    task.runs = running.iter().any(|id| *id == task.id.as_str());
                }
            }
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

    /// A turn of the program itself begins. Returns whether it is private.
    /// While private work still runs, it might be about that.
    pub(super) fn comes_back(&mut self) -> bool {
        let ended = std::mem::take(&mut self.ended);
        ended.iter().any(|ended| ended.private)
            || self.tasks.iter().any(|task| task.runs && task.private)
            || !self.only_group && ended.is_empty()
    }
}

#[cfg(test)]
#[path = "background_origin_tests.rs"]
mod tests;
