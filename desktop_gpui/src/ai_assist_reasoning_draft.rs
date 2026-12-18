//! Model identity for the editable AI Assist reasoning field.
#[derive(Debug, Default)]
pub struct ReasoningModelDraft(Option<String>);

impl ReasoningModelDraft {
    pub fn new(effective_model: Option<&str>) -> Self {
        Self(normalize(effective_model).map(ToOwned::to_owned))
    }

    /// A model identity change restores only that model's saved reasoning.
    /// Whitespace-only edits or selecting the same ID preserve the draft.
    pub fn rebind<'a>(
        &mut self,
        model_input: &str,
        inherited_model: Option<&str>,
        saved: impl FnOnce(&str) -> Option<&'a str>,
    ) -> Option<String> {
        let effective = normalize(Some(model_input)).or_else(|| normalize(inherited_model));
        if self.0.as_deref() == effective {
            return None;
        }
        self.0 = effective.map(ToOwned::to_owned);
        Some(effective.and_then(saved).unwrap_or("").to_owned())
    }
}

fn normalize(model: Option<&str>) -> Option<&str> {
    model.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(model: &str) -> Option<&'static str> {
        match model {
            "old/model" => Some("high"),
            "new/model" => Some("low"),
            _ => None,
        }
    }

    #[test]
    fn typed_models_never_inherit_the_previous_models_reasoning() {
        let mut draft = ReasoningModelDraft::new(Some("old/model"));
        assert_eq!(
            draft.rebind(" new/model ", None, saved).as_deref(),
            Some("low")
        );
        assert_eq!(draft.rebind("new/model", None, saved), None);
        assert_eq!(
            draft.rebind("another/model", None, saved).as_deref(),
            Some("")
        );
        assert_eq!(
            draft.rebind("old/model", None, saved).as_deref(),
            Some("high")
        );
    }

    #[test]
    fn blank_uses_only_an_explicit_inherited_model_and_can_remove_generation_reasoning() {
        let mut draft = ReasoningModelDraft::new(Some("old/model"));
        assert_eq!(draft.rebind("  ", Some("old/model"), saved), None);
        assert_eq!(
            draft.rebind("", Some("new/model"), saved).as_deref(),
            Some("low")
        );
        assert_eq!(draft.rebind("", None, saved).as_deref(), Some(""));
        assert_eq!(draft.rebind("", Some(" "), saved), None);
    }
}
