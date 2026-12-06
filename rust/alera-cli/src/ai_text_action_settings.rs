//! Narrow Host-authoritative CRUD for Classic Text Actions. The revision
//! covers Runtime Settings; writes never include unrelated settings.
use super::*;
use serde::Deserialize;

const MAX_SETTINGS_BYTES: usize = 512 * 1024;

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "camelCase", deny_unknown_fields)]
enum Edit {
    Create {
        name: String,
        prompt: String,
    },
    Update {
        id: String,
        name: String,
        prompt: String,
        enabled: bool,
    },
    Delete {
        id: String,
    },
    Move {
        id: String,
        direction: i8,
    },
}

fn action_snapshot(response: &Value) -> Result<(i64, RuntimeTextActionsSettings)> {
    let revision = response
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|revision| *revision >= 0)
        .ok_or_else(|| anyhow!("Host does not provide a Text Actions settings revision"))?;
    let actions = match response.get("textActions") {
        None | Some(Value::Null) => RuntimeTextActionsSettings::default(),
        Some(value) => serde_json::from_value::<RuntimeTextActionsSettings>(value.clone())
            .map_err(|_| anyhow!("Invalid Host Text Actions settings"))?,
    }
    .normalized();
    validate_text_actions_settings(&actions)?;
    if actions.actions.len() > MAX_ACTIONS {
        bail!("Text Actions catalog exceeds supported bounds");
    }
    Ok((revision, actions))
}

fn projection(response: &Value) -> Result<Value> {
    let (revision, actions) = action_snapshot(response)?;
    let value = json!({"revision": revision, "actions": actions.actions});
    if serde_json::to_vec(&value)?.len() > MAX_SETTINGS_BYTES {
        bail!("Text Actions settings exceed supported bounds");
    }
    Ok(value)
}

fn checked_fields(name: String, prompt: String) -> Result<(String, String)> {
    let name = name.trim().to_owned();
    let prompt = prompt.trim().to_owned();
    if name.is_empty()
        || name.len() > MAX_ACTION_NAME_BYTES
        || name.chars().any(char::is_control)
        || prompt.is_empty()
        || prompt.len() > MAX_INSTRUCTION_BYTES
        || prompt.contains('\0')
    {
        bail!("Enter a valid action name and instruction");
    }
    Ok((name, prompt))
}

fn index_for(actions: &RuntimeTextActionsSettings, id: &str) -> Result<usize> {
    if !valid_id(id) {
        bail!("Invalid Text Action ID");
    }
    actions
        .actions
        .iter()
        .position(|action| action.id == id)
        .ok_or_else(|| anyhow!("Text Action changed; refresh before editing"))
}

fn apply_edit(
    mut actions: RuntimeTextActionsSettings,
    edit: Edit,
) -> Result<RuntimeTextActionsSettings> {
    match edit {
        Edit::Create { name, prompt } => {
            let (name, prompt) = checked_fields(name, prompt)?;
            if actions.actions.len() >= MAX_ACTIONS {
                bail!("Too many Text Actions");
            }
            actions.actions.push(RuntimeTextAction {
                id: uuid::Uuid::new_v4().to_string(),
                name,
                prompt,
                enabled: true,
                agent_override: None,
                model_override: None,
                reasoning_by_model: Default::default(),
            });
        }
        Edit::Update {
            id,
            name,
            prompt,
            enabled,
        } => {
            let (name, prompt) = checked_fields(name, prompt)?;
            let index = index_for(&actions, &id)?;
            let action = &mut actions.actions[index];
            action.name = name;
            action.prompt = prompt;
            action.enabled = enabled;
            // Preserve Classic Agent/Model/Reasoning overrides verbatim.
        }
        Edit::Delete { id } => {
            let index = index_for(&actions, &id)?;
            actions.actions.remove(index);
        }
        Edit::Move { id, direction } => {
            let index = index_for(&actions, &id)?;
            let target = match direction {
                -1 => index.checked_sub(1),
                1 => index
                    .checked_add(1)
                    .filter(|target| *target < actions.actions.len()),
                _ => None,
            }
            .ok_or_else(|| anyhow!("Invalid Text Action order change"))?;
            actions.actions.swap(index, target);
        }
    }
    validate_text_actions_settings(&actions)?;
    if serde_json::to_vec(&actions)?.len() > MAX_SETTINGS_BYTES - 1024 {
        bail!("Text Actions settings exceed supported bounds");
    }
    Ok(actions)
}

pub(in crate::ai_commit_commands) async fn get(runtime: &Path) -> Result<Value> {
    let mut host = RuntimeHostRpcClient::connect(runtime)
        .await?
        .ok_or_else(|| anyhow!("Existing Runtime Host is offline"))?;
    let response = host
        .request_value("runtimeSettings.get", &json!({}))
        .await
        .map_err(|_| anyhow!("Text Actions settings unavailable"))?;
    projection(&response)
}

async fn read_edit<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Edit> {
    let mut header = [0; 4];
    reader
        .read_exact(&mut header)
        .await
        .context("Missing settings edit frame")?;
    let length = u32::from_le_bytes(header) as usize;
    if length == 0 || length > MAX_SELECTION_BYTES {
        bail!("Invalid settings edit size");
    }
    let mut bytes = vec![0; length];
    reader
        .read_exact(&mut bytes)
        .await
        .context("Incomplete settings edit frame")?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("Invalid Text Action edit"))
}

pub(in crate::ai_commit_commands) async fn edit<R: AsyncRead + Unpin>(
    runtime: &Path,
    expected: i64,
    mut reader: R,
) -> Result<Value> {
    if expected < 0 {
        bail!("Invalid settings revision");
    }
    let edit = tokio::time::timeout(Duration::from_secs(10), read_edit(&mut reader))
        .await
        .map_err(|_| anyhow!("Text Action edit input timed out"))??;
    let mut host = RuntimeHostRpcClient::connect(runtime)
        .await?
        .ok_or_else(|| anyhow!("Existing Runtime Host is offline"))?;
    let response = host
        .request_value("runtimeSettings.get", &json!({}))
        .await
        .map_err(|_| anyhow!("Text Actions settings unavailable"))?;
    let (revision, actions) = action_snapshot(&response)?;
    if revision != expected {
        bail!("Text Actions settings changed; refresh and retry");
    }
    let next = apply_edit(actions, edit)?;
    let response = host
        .request_value(
            "runtimeSettings.update",
            &json!({
                "expectedRevision": expected, "textActions": next
            }),
        )
        .await
        .map_err(|_| anyhow!("Text Actions edit refused; refresh before retrying"))?;
    let (revision, readback) = action_snapshot(&response)?;
    if revision != expected.saturating_add(1) || readback != next {
        bail!("Text Actions settings readback changed; refresh before editing");
    }
    projection(&response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(id: &str, name: &str) -> RuntimeTextAction {
        RuntimeTextAction {
            id: id.into(),
            name: name.into(),
            prompt: "Instruction".into(),
            enabled: true,
            agent_override: Some("claude".into()),
            model_override: Some("model".into()),
            reasoning_by_model: [("model".into(), "high".into())].into_iter().collect(),
        }
    }

    #[test]
    fn text_action_settings_edit_preserves_other_actions_and_overrides() {
        let original = RuntimeTextActionsSettings {
            actions: vec![action("a", "A"), action("b", "B")],
        };
        let updated = apply_edit(
            original.clone(),
            Edit::Update {
                id: "a".into(),
                name: " A new ".into(),
                prompt: " New instruction ".into(),
                enabled: false,
            },
        )
        .unwrap();
        assert_eq!(updated.actions[1], original.actions[1]);
        assert_eq!(
            updated.actions[0].agent_override,
            original.actions[0].agent_override
        );
        assert_eq!(
            updated.actions[0].model_override,
            original.actions[0].model_override
        );
        assert_eq!(
            updated.actions[0].reasoning_by_model,
            original.actions[0].reasoning_by_model
        );
        assert_eq!(updated.actions[0].name, "A new");
        assert!(!updated.actions[0].enabled);
        let moved = apply_edit(
            updated,
            Edit::Move {
                id: "b".into(),
                direction: -1,
            },
        )
        .unwrap();
        assert_eq!(moved.actions[0].id, "b");
        let deleted = apply_edit(moved, Edit::Delete { id: "a".into() }).unwrap();
        assert_eq!(deleted.actions, vec![original.actions[1].clone()]);
        let created = apply_edit(
            deleted,
            Edit::Create {
                name: "C".into(),
                prompt: "New".into(),
            },
        )
        .unwrap();
        assert_eq!(created.actions.len(), 2);
        assert!(created.actions[1].enabled);
        assert!(created.actions[1].agent_override.is_none());
    }

    #[test]
    fn text_action_settings_reject_duplicate_invalid_and_missing_targets() {
        let original = RuntimeTextActionsSettings {
            actions: vec![action("a", "A"), action("b", "B")],
        };
        assert!(apply_edit(
            original.clone(),
            Edit::Create {
                name: " a ".into(),
                prompt: "p".into()
            }
        )
        .is_err());
        assert!(apply_edit(
            original.clone(),
            Edit::Update {
                id: "a".into(),
                name: "A".into(),
                prompt: " ".into(),
                enabled: true
            }
        )
        .is_err());
        assert!(apply_edit(
            original.clone(),
            Edit::Delete {
                id: "missing".into()
            }
        )
        .is_err());
        assert!(apply_edit(
            original,
            Edit::Move {
                id: "a".into(),
                direction: -1
            }
        )
        .is_err());
    }

    #[test]
    fn text_action_settings_projection_does_not_include_unrelated_host_fields() {
        let data = json!({"revision":7,"textActions":{"actions":[action("a","A")]},
            "aiTextGeneration":{"customCommand":"PRIVATE_COMMAND"},"account":"PRIVATE_ACCOUNT"});
        let projected = projection(&data).unwrap();
        assert_eq!(projected["revision"], 7);
        assert!(!projected.to_string().contains("PRIVATE"));
        assert!(projection(&json!({"textActions":{"actions":[]}})).is_err());
    }
}
