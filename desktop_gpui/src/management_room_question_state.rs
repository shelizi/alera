//! Where a question stands. The Host says it with a code.
use super::{RoomQuestionEnd, RoomQuestions};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QuestionState {
    Waiting,
    Answered,
    Withdrawn,
    NotNeeded,
    Replaced,
    /// The user did in the Terminal what it waited for.
    Terminal,
    /// No longer asked, and nothing tells why.
    Closed,
}

impl QuestionState {
    pub(super) fn read(value: &Value) -> Option<Self> {
        Some(match value.as_str()? {
            "waiting" => Self::Waiting,
            "answered" => Self::Answered,
            "withdrawn" => Self::Withdrawn,
            "notNeeded" => Self::NotNeeded,
            "replaced" => Self::Replaced,
            "terminal" => Self::Terminal,
            "closed" => Self::Closed,
            _ => return None,
        })
    }
}

impl RoomQuestions {
    /// The word of the Host, or else how an older one is read.
    pub fn state(&self) -> QuestionState {
        if let Some(state) = self.host_state {
            return state;
        }
        if self.open {
            QuestionState::Waiting
        } else if self.answers.is_some() || self.answered_by.is_some() {
            QuestionState::Answered
        } else {
            match self.ended {
                Some(RoomQuestionEnd::Withdrawn { .. }) => QuestionState::Withdrawn,
                Some(RoomQuestionEnd::NotNeeded) => QuestionState::NotNeeded,
                Some(RoomQuestionEnd::Replaced) => QuestionState::Replaced,
                Some(RoomQuestionEnd::Terminal { .. }) => QuestionState::Terminal,
                None => QuestionState::Closed,
            }
        }
    }
}

#[cfg(test)]
#[path = "management_room_question_state_tests.rs"]
mod tests;
