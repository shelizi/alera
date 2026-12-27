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
        let Some(model) = self.current() else {
            return json!([]);
        };
        let models = self
            .models
            .iter()
            .map(|m| json!({"value":m.id,"name":m.name}))
            .collect();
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
