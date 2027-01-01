//! The project a message to a Bot is about. The chat shows the words of the
//! user as they are, and the Agent reads one more line below them, so a command
//! at the start stays a command.
use super::{attachments::Attachment, ManagementAgent, ManagerError};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AboutProject {
    pub id: String,
    pub name: String,
}

impl AboutProject {
    pub(super) fn event(&self) -> Value {
        json!({"id":self.id,"name":self.name})
    }
}

pub(super) fn words(text: &str, project: Option<&AboutProject>) -> String {
    let Some(project) = project else {
        return text.to_owned();
    };
    let name: String = project.name.chars().filter(|c| !c.is_control()).collect();
    // The group chat says the same in `room_prompt`.
    let line = format!("[Alera] This message is about the project {name}.");
    match text.trim().is_empty() {
        true => line,
        false => format!("{text}\n\n{line}"),
    }
}

impl ManagementAgent {
    /// What the user wrote in the chat of a Bot itself.
    pub(crate) fn prompt_about(
        &self,
        generation: &str,
        text: String,
        attached: Vec<Attachment>,
        project: Option<AboutProject>,
        wire_appendix: &str,
    ) -> Result<Value, ManagerError> {
        self.prompt_from(
            generation,
            text,
            attached,
            None,
            None,
            project,
            Value::Null,
            wire_appendix,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_project_is_named_below_the_words_and_a_command_stays_first() {
        let project = AboutProject {
            id: "p".into(),
            name: "Ale\nra".into(),
        };
        assert_eq!(words("/review", None), "/review");
        assert_eq!(
            words("/review", Some(&project)),
            "/review\n\n[Alera] This message is about the project Alera."
        );
    }
}
