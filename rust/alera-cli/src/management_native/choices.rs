//! The model and effort pickers, which both programs fill the same way.
use super::select;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// "xhigh" reads as "Extra High", like in the profiles of terminal Agents.
fn effort_name(value: &str) -> String {
    if value == "xhigh" {
        return "Extra High".into();
    }
    let mut chars = value.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Model {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) efforts: Vec<String>,
    pub(super) usual_effort: String,
    /// Whether it can review approvals by itself.
    pub(super) automatic: bool,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Choices {
    pub(super) models: Vec<Model>,
    pub(super) model: String,
    pub(super) effort: String,
}

impl Choices {
    pub(super) fn current(&self) -> Option<&Model> {
        self.models.iter().find(|model| model.id == self.model)
    }

    pub(super) fn offers_effort(&self, effort: &str) -> bool {
        self.current()
            .is_some_and(|model| model.efforts.iter().any(|e| e == effort))
    }

    pub(super) fn offers(&self, option: &str, value: &str) -> bool {
        match option {
            "model" => self.models.iter().any(|model| model.id == value),
            "effort" => self.offers_effort(value),
            _ => false,
        }
    }

    pub(super) fn options(&self) -> Value {
        if self.models.is_empty() {
            return json!([]);
        }
        let mut models: Vec<_> = self
            .models
            .iter()
            .map(|m| json!({"value":m.id,"name":m.name}))
            .collect();
        // An older Codex does not know a newer model from the settings. It
        // must still be possible to choose one that it knows.
        let Some(model) = self.current() else {
            models.insert(0, json!({"value":self.model,"name":self.model}));
            return json!([select("model", "Model", "model", &self.model, models)]);
        };
        let mut options = vec![select("model", "Model", "model", &self.model, models)];
        if self.offers_effort(&self.effort) {
            let efforts = model
                .efforts
                .iter()
                .map(|e| json!({"value":e,"name":effort_name(e)}))
                .collect();
            options.push(select(
                "effort",
                "Reasoning Effort",
                "thought_level",
                &self.effort,
                efforts,
            ));
        }
        json!(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_the_program_does_not_know_can_be_replaced() {
        let known = Model {
            id: "known".into(),
            name: "Known".into(),
            ..Model::default()
        };
        let choices = Choices {
            models: vec![known],
            model: "newer".into(),
            effort: String::new(),
        };
        let options = choices.options();
        assert_eq!(options[0]["currentValue"], "newer");
        assert_eq!(options[0]["options"][1]["value"], "known");
        assert!(choices.offers("model", "known"));
        assert_eq!(Choices::default().options(), json!([]));
    }
}
