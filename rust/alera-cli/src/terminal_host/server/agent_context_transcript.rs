//! Fail-closed, read-only fallback for native completed-turn Agent reports.
//!
//! Some Hook versions omit the final assistant text, but include an original
//! provider Session UUID + transcript path. Only read when that exact native
//! file independently proves a configured provider root and registered Host
//! Worktree. Never follow arbitrary Hook paths or expose tool/reasoning data.
use std::path::{Path, PathBuf};

use alera_core::runtime::{DeliveredMessage, RuntimeStore, WorkspaceStatus};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::{
    discover_exact_native_history, HistoryScanPolicy, ProviderHistoryRoot,
    RegisteredHistoryWorkspace,
};
use crate::agent_status::AgentHookEvent;

use super::agent_history_transcript::Message;
use super::agent_waiting_prompts::PromptQueue;

type Read<T> = fn(&Path, &str, &str) -> std::io::Result<Option<T>>;

fn verified_message<T>(
    read: Read<T>,
    provider: &str,
    native: &str,
    claimed_path: &Path,
    roots: &[ProviderHistoryRoot],
    workspace: &RegisteredHistoryWorkspace,
) -> Option<T> {
    if !matches!(provider, "claude" | "codex")
        || Uuid::parse_str(native).ok()?.to_string() != native
        || !claimed_path.is_absolute()
    {
        return None;
    }
    let canonical = std::fs::canonicalize(claimed_path).ok()?;
    let matching: Vec<ProviderHistoryRoot> = roots
        .iter()
        .filter(|root| root.provider == provider)
        .filter(|root| {
            std::fs::canonicalize(&root.path)
                .ok()
                .is_some_and(|registered| canonical.starts_with(registered))
        })
        .cloned()
        .collect();
    if matching.is_empty() {
        return None;
    }
    let proof = discover_exact_native_history(
        &matching,
        std::slice::from_ref(workspace),
        HistoryScanPolicy {
            index_user_text: false,
            max_files: 64,
        },
        native,
    );
    if !proof.source_proofs.iter().any(|source| {
        source.provider == provider
            && source.workspace_id == workspace.workspace_id
            && source.project_id == workspace.project_id
            && source.runtime_instance_id == workspace.runtime_instance_id
            && source.native_session_id == native
            && source.canonical_file == canonical
    }) {
        return None;
    }
    read(&canonical, provider, native).ok()?
}

/// What the Agent of a Hook said last, and when.
pub(super) struct AgentWords {
    pub text: String,
    pub said_at: Option<DateTime<Utc>>,
}

/// A newer user message without an assistant reply is not a report.
#[cfg(test)]
fn words_of_agent(message: Message) -> Option<String> {
    (message.role == "assistant").then_some(message.text)
}

/// Only called when a native completed-turn Hook did not provide fresh text.
/// The Hook already passed the Host's live Terminal/Workspace/Tab check.
/// `after` is when the turn before ended: what was said until then was already
/// its report.
pub(super) async fn completed_hook_report(
    store: &RuntimeStore,
    event: &AgentHookEvent,
    after: Option<DateTime<Utc>>,
) -> Option<String> {
    if event.agent_type == "agy" {
        return super::agent_context_agy::completed_agy_report(store, event).await;
    }
    if event.agent_type == "copilot" {
        return super::agent_context_copilot::completed_report(&event.payload).await;
    }
    let name = event
        .event_name
        .as_deref()
        .or_else(|| event.payload["hook_event_name"].as_str())
        .or_else(|| event.payload["hookEventName"].as_str());
    if !name.is_some_and(|name| name.eq_ignore_ascii_case("Stop"))
        || !matches!(event.agent_type.as_str(), "claude" | "codex")
    {
        return None;
    }
    let words = latest_words(store, event).await?;
    let old = matches!((words.said_at, after), (Some(said), Some(after)) if said <= after);
    (!old).then_some(words.text)
}

/// The last thing the Agent of a Hook said, also in the middle of a turn.
pub(super) async fn latest_words(store: &RuntimeStore, event: &AgentHookEvent) -> Option<AgentWords> {
    let message = latest_message(store, event).await?;
    (message.role == "assistant").then(|| AgentWords {
        said_at: message.said_at(),
        text: message.text,
    })
}

/// The last message of either side in the conversation of a Hook.
pub(super) async fn latest_message(
    store: &RuntimeStore,
    event: &AgentHookEvent,
) -> Option<Message> {
    let read = super::agent_history_transcript::read_latest_visible_message;
    message_of(read, store, event).await
}

/// How the conversation of a Hook began.
pub(super) async fn first_message(store: &RuntimeStore, event: &AgentHookEvent) -> Option<Message> {
    let read = super::agent_history_transcript::read_first_visible_message;
    message_of(read, store, event).await
}

/// The IDs of the `sent` messages that the turn which ends here did not answer
/// for certain. None of them when the transcript of the Agent cannot be read.
pub(super) async fn unanswered(
    store: &RuntimeStore,
    event: &AgentHookEvent,
    sent: &[DeliveredMessage],
) -> Vec<String> {
    match message_of(super::turn_inputs::read, store, event).await {
        Some(inputs) => inputs.unanswered(sent),
        None => Vec::new(),
    }
}

/// The IDs of the `sent` messages that were read in a turn that was over at
/// `end`. None of them when the transcript of the Agent cannot be read.
pub(super) async fn read_before(
    store: &RuntimeStore,
    event: &AgentHookEvent,
    sent: &[DeliveredMessage],
    end: DateTime<Utc>,
) -> Vec<String> {
    match message_of(super::turn_inputs::read, store, event).await {
        Some(inputs) => inputs.read_before(sent, end),
        None => Vec::new(),
    }
}

/// What was typed to Claude Code while it worked, which other Agents do not
/// write down. None when it cannot be known.
pub(super) async fn prompt_queue(
    store: &RuntimeStore,
    event: &AgentHookEvent,
) -> Option<PromptQueue> {
    if event.agent_type != "claude" {
        return None;
    }
    message_of(super::agent_waiting_prompts::read, store, event).await
}

async fn message_of<T: Send + 'static>(
    read: Read<T>,
    store: &RuntimeStore,
    event: &AgentHookEvent,
) -> Option<T> {
    if !matches!(event.agent_type.as_str(), "claude" | "codex") {
        return None;
    }
    let native = event.payload["session_id"]
        .as_str()
        .or_else(|| event.payload["sessionId"].as_str())?;
    if Uuid::parse_str(native).ok()?.to_string() != native {
        return None;
    }
    let path = event.payload["transcript_path"]
        .as_str()
        .or_else(|| event.payload["transcriptPath"].as_str())?;
    if path.is_empty() || path.len() > 4096 {
        return None;
    }
    let workspace = store.find_workspace(&event.workspace_id).await.ok()??;
    if workspace.status != WorkspaceStatus::Active
        || workspace.instance_id.is_empty()
        || workspace.project_id.is_empty()
    {
        return None;
    }
    let known = RegisteredHistoryWorkspace {
        runtime_instance_id: workspace.instance_id,
        project_id: workspace.project_id,
        workspace_id: workspace.id,
        path: PathBuf::from(workspace.path),
    };
    let settings = store.agent_quota_settings().await.ok()?;
    let roots = search_roots(&settings).await;
    let provider = event.agent_type.clone();
    let native = native.to_owned();
    let path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        verified_message(read, &provider, &native, &path, &roots, &known)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn verified_latest_report(
        provider: &str,
        native: &str,
        path: &Path,
        roots: &[ProviderHistoryRoot],
        workspace: &RegisteredHistoryWorkspace,
    ) -> Option<String> {
        let read = super::super::agent_history_transcript::read_latest_visible_message;
        verified_message(read, provider, native, path, roots, workspace).and_then(words_of_agent)
    }

    #[test]
    fn registered_codex_native_answer_filters_tool_output_and_foreign_paths() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("project");
        let sessions = dir.path().join("codex/sessions/2026/11/22");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&sessions).unwrap();
        let id = "550e8400-e29b-41d4-a716-446655440015";
        let file = sessions.join(format!("rollout-2026-11-22T01-00-00-{id}.jsonl"));
        let other = "550e8400-e29b-41d4-a716-446655440016";
        let lines = [
            json!({"type":"session_meta","payload":{"id":id,"cwd":workspace}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"修正 Agent Context"}}),
            json!({"type":"event_msg","payload":{"type":"exec_command_output","message":"PRIVATE TOOL"}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","message":"已完成修復與驗證"}}),
        ];
        std::fs::write(
            &file,
            lines
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
        let roots = [ProviderHistoryRoot {
            provider: "codex",
            account_id: "default".into(),
            path: dir.path().join("codex/sessions"),
        }];
        let registered = RegisteredHistoryWorkspace {
            runtime_instance_id: "local".into(),
            project_id: "project-1".into(),
            workspace_id: "workspace-1".into(),
            path: workspace.clone(),
        };
        assert_eq!(
            verified_latest_report("codex", id, &file, &roots, &registered).as_deref(),
            Some("已完成修復與驗證")
        );
        assert!(verified_latest_report("codex", other, &file, &roots, &registered).is_none());
        let foreign = RegisteredHistoryWorkspace {
            path: dir.path().join("other"),
            ..registered.clone()
        };
        assert!(verified_latest_report("codex", id, &file, &roots, &foreign).is_none());
        let foreign_roots = [ProviderHistoryRoot {
            provider: "codex",
            account_id: "unrelated".into(),
            path: dir.path().join("unknown/sessions"),
        }];
        assert!(verified_latest_report("codex", id, &file, &foreign_roots, &registered).is_none());

        // A newer unresolved prompt must not resurrect an older report.
        use std::io::Write;
        let mut append = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        writeln!(
            append,
            "{}",
            json!({
                "type":"event_msg",
                "payload":{"type":"user_message","message":"下一個問題"}
            })
        )
        .unwrap();
        drop(append);
        assert!(verified_latest_report("codex", id, &file, &roots, &registered).is_none());
    }

    #[test]
    fn claude_sidechains_and_tool_results_never_become_progress() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("project");
        let root = dir.path().join(".claude/projects/-project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&workspace).unwrap();
        let id = "550e8400-e29b-41d4-a716-446655440017";
        let file = root.join(format!("{id}.jsonl"));
        let lines = [
            json!({"type":"user","sessionId":id,"cwd":workspace,"message":{"role":"user","content":"測試"}}),
            json!({"type":"assistant","sessionId":id,"message":{"role":"assistant","content":[{"type":"text","text":"完成 3 項修復"},{"type":"tool_use","name":"Bash","input":"SECRET"}]}}),
            json!({"type":"user","sessionId":id,"message":{"role":"user","content":[{"type":"tool_result","content":"PRIVATE TOOL"}]}}),
        ];
        std::fs::write(
            &file,
            lines
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n",
        )
        .unwrap();
        let roots = [ProviderHistoryRoot {
            provider: "claude",
            account_id: "default".into(),
            path: dir.path().join(".claude/projects"),
        }];
        let known = RegisteredHistoryWorkspace {
            runtime_instance_id: "local".into(),
            project_id: "p".into(),
            workspace_id: "w".into(),
            path: workspace,
        };
        assert_eq!(
            verified_latest_report("claude", id, &file, &roots, &known).as_deref(),
            Some("完成 3 項修復")
        );
        let wrong = root.join("different-session.jsonl");
        assert!(verified_latest_report("claude", id, &wrong, &roots, &known).is_none());
    }
}
