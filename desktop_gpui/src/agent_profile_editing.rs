//! Whole-profile editing for the settings page. The structure (name, adapter,
//! launch mode, Managed options, routing) is written first; the user's command
//! and prompt follow. Managed options, command and prompt travel on stdin.
use super::*;
use crate::managed_agent_profile::ManagedConfig;
use alera_core::agent_descriptor::agent_descriptor;

/// Everything the profile editor shows. Kept in the open editor only.
#[derive(Clone, PartialEq)]
pub struct AgentProfileDocument {
    pub id: String,
    pub revision: i64,
    pub draft: AgentProfileDraft,
}

/// Result of saving both parts of a profile.
pub struct AgentProfileSave {
    pub document: AgentProfileDocument,
    /// Why the command and prompt were not saved with the rest.
    pub incomplete: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct AgentProfileDraft {
    pub name: String,
    pub agent_type: String,
    pub managed: bool,
    pub command: String,
    pub custom_prompt: String,
    pub managed_config: ManagedConfig,
    pub description: String,
    pub quota_group: String,
}

pub(super) struct ProfileStructure<'a> {
    observed: Option<(&'a str, i64)>,
    draft: &'a AgentProfileDraft,
    /// Adapter default sent when the Host needs a command to change mode.
    seed_command: Option<&'static str>,
    confirm_reduced_protections: bool,
    pub(super) managed_config: String,
}

impl ProfileStructure<'_> {
    pub(super) fn push_args(&self, args: &mut Vec<OsString>) {
        let mut push = |text: String| args.push(OsString::from(text));
        match self.observed {
            Some((id, revision)) => {
                push("update".into());
                push(format!("--profile-id={id}"));
                push(format!("--expected-revision={revision}"));
            }
            None => push("create".into()),
        }
        let draft = self.draft;
        push(format!("--name={}", draft.name));
        push(format!("--agent-type={}", draft.agent_type));
        if draft.managed {
            push("--launch-mode=managed".into());
            push("--managed-config-stdin".into());
        } else {
            push("--launch-mode=command".into());
        }
        if let Some(command) = self.seed_command {
            push(format!("--command={command}"));
        }
        for (flag, value) in [
            ("description", &draft.description),
            ("quota-group", &draft.quota_group),
        ] {
            if !value.is_empty() {
                push(format!("--{flag}={value}"));
            } else if self.observed.is_some() {
                push(format!("--clear-{flag}"));
            }
        }
        if self.confirm_reduced_protections {
            push("--confirm-reduced-protections".into());
        }
    }

    pub(super) fn stdin(&self) -> Option<&[u8]> {
        self.draft
            .managed
            .then_some(self.managed_config.as_bytes())
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn parse_profile_document(value: &Value) -> io::Result<AgentProfileDocument> {
    let content = parse_profile_content_fields(value)?;
    let routing = parse_profile_routing_fields(value)?;
    let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default();
    let managed_config = match value.get("managedConfig") {
        Some(Value::Object(config)) => config.clone(),
        None | Some(Value::Null) => ManagedConfig::new(),
        _ => return Err(invalid("Host Managed Profile config is invalid")),
    };
    Ok(AgentProfileDocument {
        id: content.id,
        revision: content.revision,
        draft: AgentProfileDraft {
            name: validate_profile_name(text("name"))?,
            agent_type: agent_descriptor(text("agentType"))
                .ok_or_else(|| invalid("Host Agent Profile adapter is unknown"))?
                .id
                .to_owned(),
            managed: content.managed,
            command: if content.managed { String::new() } else { content.command },
            custom_prompt: content.custom_prompt,
            managed_config,
            description: routing.description,
            quota_group: routing.quota_group,
        },
    })
}

fn seed_command(
    observed: Option<&AgentProfileDraft>,
    draft: &AgentProfileDraft,
) -> Option<&'static str> {
    if draft.managed
        || observed.is_some_and(|old| !old.managed && old.agent_type == draft.agent_type)
    {
        return None;
    }
    agent_descriptor(&draft.agent_type).map(|agent| agent.default_command)
}

/// Whether the first write is needed; the Host rejects one that changes nothing.
fn structure_changed(observed: Option<&AgentProfileDraft>, draft: &AgentProfileDraft) -> bool {
    observed.is_none_or(|old| {
        old.name != draft.name
            || old.agent_type != draft.agent_type
            || old.managed != draft.managed
            || (draft.managed && old.managed_config != draft.managed_config)
            || old.description != draft.description
            || old.quota_group != draft.quota_group
    })
}

impl RuntimeCliBridge {
    pub fn load_agent_profile_document(
        &self,
        selected: &AgentProfileRow,
    ) -> io::Result<AgentProfileDocument> {
        if !safe_runtime_id(&selected.id, 128) {
            return Err(invalid("Invalid Host Profile ID"));
        }
        let value =
            self.invoke_existing_host_agent(AllowedAgentRequest::Show { id: &selected.id })?;
        let document = parse_profile_document(&value)?;
        if document.id != selected.id {
            return Err(invalid("Host returned a different Agent Profile"));
        }
        Ok(document)
    }

    /// An error means nothing was saved. When only the second write fails, the
    /// returned document holds what the Host has now, so a retry continues it.
    pub fn save_agent_profile_document(
        &self,
        observed: Option<&AgentProfileDocument>,
        draft: &AgentProfileDraft,
        confirm_reduced_protections: bool,
    ) -> io::Result<AgentProfileSave> {
        let mut draft = draft.clone();
        draft.name = validate_profile_name(&draft.name)?;
        (draft.description, draft.quota_group) =
            validate_profile_routing_fields(&draft.description, &draft.quota_group)?;
        if !draft.managed {
            draft.command = validate_edit_command(&draft.command)?;
        }
        draft.custom_prompt = draft.custom_prompt.trim().to_owned();
        if !draft.custom_prompt.is_empty() {
            validate_edit_prompt(&draft.custom_prompt)?;
        }
        let old = observed.map(|document| &document.draft);
        let seed = seed_command(old, &draft);
        let mut row = AgentProfileRow {
            id: observed.map(|o| o.id.clone()).unwrap_or_default(),
            name: draft.name.clone(),
            agent_type: draft.agent_type.clone(),
            managed: draft.managed,
            revision: observed.map(|o| o.revision),
        };
        let structure = structure_changed(old, &draft);
        if structure {
            let request = ProfileStructure {
                observed: observed.map(|o| (o.id.as_str(), o.revision)),
                draft: &draft,
                seed_command: seed,
                confirm_reduced_protections,
                managed_config: Value::Object(draft.managed_config.clone()).to_string(),
            };
            let saved = parse_saved_profile(
                self.invoke_existing_host_agent(AllowedAgentRequest::SaveStructure(&request))?,
            )?;
            if saved.name != draft.name
                || saved.managed != draft.managed
                || observed.is_some_and(|o| o.id != saved.id)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Host did not confirm the saved Agent Profile",
                ));
            }
            row = saved;
        }
        let stored_command = seed.or_else(|| old.map(|old| old.command.as_str()));
        let wanted = draft.clone();
        let command = (!wanted.managed && stored_command != Some(wanted.command.as_str()))
            .then_some(wanted.command.as_str());
        let stored_prompt = old.map_or("", |old| old.custom_prompt.trim());
        let prompt_changed = stored_prompt != wanted.custom_prompt;
        let mut incomplete = None;
        let clear = prompt_changed && wanted.custom_prompt.is_empty();
        let prompt = (prompt_changed && !clear).then_some(wanted.custom_prompt.as_str());
        if command.is_some() || prompt_changed {
            match self.update_agent_profile_command_prompt(&row, command, prompt, clear) {
                Ok(saved) => row = saved,
                Err(error) if !structure => return Err(error),
                Err(error) => {
                    incomplete = Some(error.to_string());
                    draft.command = stored_command.unwrap_or_default().to_owned();
                    draft.custom_prompt = stored_prompt.to_owned();
                }
            }
        }
        Ok(AgentProfileSave {
            document: AgentProfileDocument {
                id: row.id,
                revision: row.revision.unwrap_or_default(),
                draft,
            },
            incomplete,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn draft() -> AgentProfileDraft {
        AgentProfileDraft {
            name: "Review".into(),
            agent_type: "codex".into(),
            command: "codex --secret".into(),
            custom_prompt: "private prompt".into(),
            ..Default::default()
        }
    }

    fn args(structure: &ProfileStructure<'_>) -> Vec<String> {
        let mut args = Vec::new();
        structure.push_args(&mut args);
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn user_text_and_managed_options_never_reach_the_arguments() {
        let mut value = draft();
        value.managed = true;
        value.managed_config = json!({"model":"private-model"}).as_object().cloned().unwrap();
        let request = ProfileStructure {
            observed: Some(("profile_1", 4)),
            draft: &value,
            seed_command: seed_command(None, &value),
            confirm_reduced_protections: false,
            managed_config: Value::Object(value.managed_config.clone()).to_string(),
        };
        let argv = args(&request);
        assert!(argv.contains(&"--expected-revision=4".to_owned()));
        assert!(argv.contains(&"--clear-description".to_owned()));
        assert!(!argv.iter().any(|arg| arg.contains("private") || arg.contains("secret")));
        assert_eq!(request.stdin(), Some(br#"{"model":"private-model"}"#.as_slice()));
    }

    #[test]
    fn command_mode_starts_from_the_adapter_default() {
        let value = draft();
        assert_eq!(seed_command(None, &value), Some("codex"));
        assert_eq!(seed_command(Some(&value), &value), None);
        let mut managed = draft();
        managed.managed = true;
        assert_eq!(seed_command(Some(&managed), &value), Some("codex"));
        assert_eq!(seed_command(Some(&value), &managed), None);
    }

    #[test]
    fn a_command_only_edit_skips_the_structure_write() {
        let old = draft();
        let mut next = draft();
        next.command = "codex --other".into();
        next.custom_prompt.clear();
        assert!(!structure_changed(Some(&old), &next));
        next.quota_group = "openai".into();
        assert!(structure_changed(Some(&old), &next));
        assert!(structure_changed(None, &old));
    }

    #[test]
    fn documents_keep_every_managed_option() {
        let document = parse_profile_document(&json!({
            "id":"profile_1","name":"Review","agentType":"codex","launchMode":"managed",
            "command":"codex","customPrompt":"","description":"d","quotaGroup":null,
            "managedConfig":{"model":"m","effort":"high"},"revision":2
        }))
        .unwrap();
        assert!(document.draft.managed);
        assert!(document.draft.command.is_empty());
        assert_eq!(document.draft.managed_config.len(), 2);
        assert_eq!(document.draft.quota_group, "");
    }
}
