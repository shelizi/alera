//! The editor assistant (Ctrl+I) may be set to act without asking. Only a turn
//! that the desktop of this computer began counts, each request is answered
//! with "allow once", and nothing of the Agent's own settings changes.
use super::*;

/// What one turn lists of what was allowed for it.
const MAX_LISTED: usize = 50;

#[derive(Default)]
pub(super) struct Unasked {
    /// The turn the desktop began. A Host that takes over asks again.
    turn: Option<String>,
    done: Vec<Value>,
}

impl State {
    pub(super) fn acts_unasked(&self) -> bool {
        self.turn.is_some() && self.unasked.turn == self.turn
    }

    /// The one choice that allows this request and nothing after it. A request
    /// whose details changed, or that asks a question, is left to the user.
    pub(super) fn allow_once_unasked(&self, params: &Value, review: &Value) -> Option<String> {
        if !self.acts_unasked() {
            return None;
        }
        let mut once = params["options"]
            .as_array()?
            .iter()
            .filter(|option| option["kind"] == "allow_once")
            .filter_map(|option| option["optionId"].as_str())
            .filter(|id| management_permission_review::permits(review, id));
        let first = once.next()?;
        once.next().is_none().then(|| first.to_owned())
    }

    pub(super) fn note_unasked(&mut self, review: &Value) {
        if self.unasked.done.len() < MAX_LISTED {
            self.unasked.done.push(done(&review["toolCall"]));
        }
    }

    pub(super) fn report_unasked(&self, status: &mut Value) {
        if !self.unasked.done.is_empty() {
            status["allowedUnasked"] = json!(self.unasked.done);
        }
    }
}

/// What was allowed, short enough to list.
fn done(call: &Value) -> Value {
    let short = |text: &str| text.chars().take(300).collect::<String>();
    let raw = &call["rawInput"];
    let command = match &raw["command"] {
        Value::String(command) => Some(short(command)),
        Value::Array(parts) => Some(short(
            &parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        )),
        _ => None,
    };
    let path = ["file_path", "path"]
        .iter()
        .find_map(|key| raw[*key].as_str())
        .or_else(|| call["locations"][0]["path"].as_str())
        .map(short);
    json!({"title": call["title"].as_str().map(short), "command": command, "path": path})
}

impl ManagementAgent {
    /// `turn` of the run of `generation` was begun by the desktop for the
    /// editor assistant.
    pub(crate) fn allow_unasked(&self, generation: &str, turn: &str) {
        if let Ok(run) = self.exact(generation) {
            let mut s = state(&run.shared);
            if s.turn.as_deref() == Some(turn) && s.unasked.turn.as_deref() != Some(turn) {
                s.unasked = Unasked {
                    turn: Some(turn.to_owned()),
                    done: Vec::new(),
                };
            }
        }
    }

    /// Somebody else spoke to it, so it asks again.
    pub(crate) fn ask_again(&self, generation: &str) {
        if let Ok(run) = self.exact(generation) {
            state(&run.shared).unasked.turn = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_once_only_in_a_turn_of_the_desktop() {
        let mut s = State::new(ManagementProvider::ALL[0]);
        let params = json!({"options":[
            {"optionId":"always","kind":"allow_always"},
            {"optionId":"once","kind":"allow_once"},
        ]});
        let review = json!({"reason":"ready","selectableOptionIds":["always","once"]});
        s.turn = Some("one".into());
        assert_eq!(s.allow_once_unasked(&params, &review), None);
        s.unasked.turn = s.turn.clone();
        assert_eq!(
            s.allow_once_unasked(&params, &review).as_deref(),
            Some("once")
        );
        let changed = json!({"reason":"toolEvidenceChanged","selectableOptionIds":[]});
        assert_eq!(s.allow_once_unasked(&params, &changed), None);
        let question = json!({"options":[
            {"optionId":"a","kind":"allow_once"},
            {"optionId":"b","kind":"allow_once"},
        ]});
        let both = json!({"reason":"ready","selectableOptionIds":["a","b"]});
        assert_eq!(s.allow_once_unasked(&question, &both), None);
        s.turn = Some("two".into());
        assert_eq!(s.allow_once_unasked(&params, &review), None);
    }
}
