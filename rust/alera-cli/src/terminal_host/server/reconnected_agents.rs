//! Finds out what the Agents do in Terminals that outlived the last Host. A
//! Hook only reports a change, so an Agent that was idle then would stay
//! unknown until a person typed there, and nobody else could reach it.
//!
//! Nothing is assumed. The process of the Agent has to run below the shell, and
//! either its own transcript ends with a finished turn, or the last Host saw no
//! turn begin after the finished one. Everything else stays unknown.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use alera_core::runtime::RuntimeStore;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use super::agent_hook_settings::AgentHookSettingsQuery;
use super::agent_title_state::AgentTitleState;
use super::requests::terminal_session_id_from_tab;
use super::{ServerActor, ServerCommand};
use crate::agent_history_sync::search_roots;
use crate::agent_session_history_scan::ProviderHistoryRoot;
use crate::terminal_host::orchestration::agent_context::AgentContextOverview;
use crate::terminal_host::orchestration::agent_presence::{AgentPresence, AgentPresenceState};
use crate::terminal_host::session::Session;

const TAIL: u64 = 1024 * 1024;

/// How the last turn of a conversation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Open,
    Finished,
    Interrupted,
}

struct Candidate {
    session: String,
    instance: u64,
    tab: String,
    agent: &'static str,
}

/// An Agent that waits at its prompt.
pub(super) struct Reconnected {
    session: String,
    instance: u64,
    agent: &'static str,
    conversation: String,
    native: String,
    interrupted: bool,
    since: DateTime<Utc>,
    words: Option<String>,
    context: AgentContextOverview,
}

fn time(record: &Value) -> Option<DateTime<Utc>> {
    let time = DateTime::parse_from_rfc3339(record["timestamp"].as_str()?).ok()?;
    Some(time.with_timezone(&Utc))
}

fn claude_turn(record: &Value) -> Option<Turn> {
    // Claude Code also shortens a conversation while it waits, and writes the
    // summary as if the user had said it. What came before tells how it stands.
    let not_said = ["isSidechain", "isMeta", "isCompactSummary"];
    if not_said.iter().any(|mark| record[*mark] == true) {
        return None;
    }
    let message = &record["message"];
    match record["type"].as_str()? {
        "assistant" => Some(match message["stop_reason"].as_str() {
            Some("end_turn" | "stop_sequence") => Turn::Finished,
            _ => Turn::Open,
        }),
        "user" => {
            let content = &message["content"];
            let text = content.as_str().or_else(|| content[0]["text"].as_str());
            let text = text.unwrap_or_default();
            // Commands like /model run in the program and start no turn.
            if ["<command-name>", "<local-command", "<bash-"]
                .iter()
                .any(|own| text.starts_with(own))
            {
                return None;
            }
            let stopped = text.starts_with("[Request interrupted by user");
            Some(if stopped {
                Turn::Interrupted
            } else {
                Turn::Open
            })
        }
        _ => None,
    }
}

fn codex_turn(record: &Value) -> Option<Turn> {
    if record["type"] != "event_msg" {
        return None;
    }
    match record["payload"]["type"].as_str()? {
        "task_started" | "turn_started" | "user_message" => Some(Turn::Open),
        "task_complete" | "turn_complete" => Some(Turn::Finished),
        "turn_aborted" => Some(Turn::Interrupted),
        _ => None,
    }
}

/// Reads the end only, because a transcript can be very long.
fn last_turn(agent: &str, path: &Path) -> Option<(Turn, Option<DateTime<Utc>>)> {
    let read: fn(&Value) -> Option<Turn> = match agent {
        "claude" => claude_turn,
        "codex" => codex_turn,
        _ => return None,
    };
    let mut file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines().rev().find_map(|line| {
        let record: Value = serde_json::from_str(line).ok()?;
        Some((read(&record)?, time(&record)))
    })
}

/// The transcript of exactly this conversation. Claude Code names the file after
/// it. Copies of it lie with other accounts, and the one in use is the newest.
fn claude_transcript(native: &str, roots: &[ProviderHistoryRoot]) -> Option<PathBuf> {
    uuid::Uuid::parse_str(native).ok()?;
    let name = format!("{native}.jsonl");
    roots
        .iter()
        .filter(|root| root.provider == "claude")
        .filter_map(|root| std::fs::read_dir(&root.path).ok())
        .flat_map(|projects| projects.flatten())
        .map(|project| project.path().join(&name))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file)))
        .max()
        .map(|(_, file)| file)
}

async fn find_idle(
    store: &RuntimeStore,
    candidates: Vec<Candidate>,
) -> anyhow::Result<Vec<Reconnected>> {
    let settings = AgentHookSettingsQuery::new(store)
        .load()
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let roots = search_roots(&store.agent_quota_settings().await?).await;
    let finished = store.agent_activity().await?;
    let mut idle = Vec::new();
    for candidate in candidates {
        let agent = candidate.agent;
        let Some(tab) = store.find_workspace_tab(&candidate.tab).await? else {
            continue;
        };
        let session = terminal_session_id_from_tab(&tab).unwrap_or_else(|| tab.id.clone());
        let state = AgentTitleState::read(&tab).filter(|state| {
            !state.closed
                && state.agent.as_deref() == Some(agent)
                && session == candidate.session
                && settings.is_enabled(agent)
        });
        let Some((state, native)) = state.and_then(|state| {
            let native = state.native_id.clone()?;
            Some((state, native))
        }) else {
            continue;
        };
        let known = finished
            .iter()
            .find(|turn| turn.tab_id == tab.id && turn.session_id == session)
            .filter(|turn| turn.agent_type == agent);
        let (id, roots) = (native.clone(), roots.clone());
        let codex = state.codex_transcript_path.clone().map(PathBuf::from);
        let said = tokio::task::spawn_blocking(move || {
            let file = match agent {
                "claude" => claude_transcript(&id, &roots),
                "codex" => codex,
                _ => None,
            };
            last_turn(agent, &file?)
        })
        .await?;
        let recorded = known
            .filter(|turn| turn.turn_open == Some(false))
            .map(|turn| {
                let how = if turn.interrupted {
                    Turn::Interrupted
                } else {
                    Turn::Finished
                };
                (how, None)
            });
        let Some((turn, at)) = said.or(recorded).filter(|(turn, _)| *turn != Turn::Open) else {
            continue;
        };
        let at_end = known.and_then(|turn| DateTime::from_timestamp_micros(turn.finished_at));
        let words = state.report_sources.values().next_back().cloned();
        idle.push(Reconnected {
            session: candidate.session,
            instance: candidate.instance,
            agent,
            conversation: state.conversation_id,
            native,
            interrupted: turn == Turn::Interrupted,
            since: at_end.max(at).unwrap_or_else(Utc::now),
            words: words.or_else(|| known.map(|turn| turn.preview.clone())),
            context: state.context_overview.unwrap_or_default(),
        });
    }
    Ok(idle)
}

impl ServerActor {
    /// Called after a look at the processes below the shells. Each Terminal is
    /// examined once, as soon as an Agent is seen in it.
    pub(super) async fn look_at_reconnected_agents(&mut self) {
        let mut candidates = Vec::new();
        for (id, session) in &mut self.sessions {
            let seen = &session.agent_identity;
            if !seen.unheard || seen.examined || !session.running() {
                continue;
            }
            if self.agent_presence.get(id).is_some() {
                session.agent_identity.examined = true;
                continue;
            }
            let Some(agent) = session.agent_identity.detected else {
                continue;
            };
            session.agent_identity.examined = true;
            candidates.push(Candidate {
                session: id.clone(),
                instance: session.instance_id(),
                tab: session.tab_id.clone(),
                agent,
            });
        }
        if candidates.is_empty() {
            return;
        }
        // Transcripts are looked for beside the Host, which goes on meanwhile.
        let (store, inbox) = (self.runtime_store.clone(), self.inbox.clone());
        tokio::spawn(async move {
            match find_idle(&store, candidates).await {
                Ok(idle) => drop(inbox.send(ServerCommand::ReconnectedAgents(idle))),
                Err(error) => {
                    tracing::warn!(%error, "What reconnected Agents do could not be found out")
                }
            }
        });
    }

    /// Whether this Host took the Terminal over and knows no Agent there, so it
    /// may hold only the shell.
    pub(super) fn may_be_a_plain_shell(&self, session: &str) -> bool {
        let taken_over = |live: &Session| {
            live.agent_identity.unheard && live.first_message_provider().is_err()
        };
        self.sessions.get(session).is_some_and(taken_over)
            && self.agent_presence.get(session).is_none()
    }

    /// No turn ended, so nobody hears of one.
    pub(super) async fn restore_idle_agents(&mut self, idle: Vec<Reconnected>) {
        let mut changes = Vec::new();
        let mut ready = Vec::new();
        for found in idle {
            let handle = found.session.as_str();
            // It may have reported or ended meanwhile.
            let Some(session) = self.sessions.get(handle).filter(|session| {
                session.running()
                    && session.instance_id() == found.instance
                    && session.agent_identity.detected == Some(found.agent)
            }) else {
                continue;
            };
            if self.agent_presence.get(handle).is_some() {
                continue;
            }
            let tab = self.runtime_store.find_workspace_tab(&session.tab_id).await;
            let same = tab
                .ok()
                .flatten()
                .and_then(|tab| AgentTitleState::read(&tab));
            if !same.is_some_and(|state| {
                !state.closed
                    && state.conversation_id == found.conversation
                    && state.native_id.as_deref() == Some(found.native.as_str())
            }) {
                continue;
            }
            let presence = AgentPresence {
                agent_type: found.agent.to_owned(),
                state: AgentPresenceState::Done,
                state_started_at: found.since,
                updated_at: Utc::now(),
                prompt: String::new(),
                tool_name: None,
                tool_input: None,
                last_assistant_message: found.words,
                interrupted: found.interrupted.then_some(true),
                context: found.context,
                conversation_id: Some(found.conversation),
            };
            changes.push(json!({
                "terminalSessionId": handle,
                "workspaceId": session.workspace_id,
                "tabId": session.tab_id,
                "agentType": presence.agent_type,
                "state": presence.state.as_str(),
                "stateStartedAt": presence.state_started_at.to_rfc3339(),
                "updatedAt": presence.updated_at.to_rfc3339(),
                "prompt": presence.prompt,
                "lastAssistantMessage": presence.last_assistant_message,
                "contextOverview": presence.context_payload(),
                "contextChanged": true,
                "interrupted": presence.interrupted,
            }));
            tracing::info!(
                agent = found.agent,
                "an idle Agent of the last Host is reachable again"
            );
            self.agent_presence.update_full(handle, presence);
            if !found.interrupted {
                ready.push(handle.to_owned());
            }
        }
        if changes.is_empty() {
            return;
        }
        self.broadcast_agent_presence_changes(changes);
        self.notice_room_agents();
        self.notice_room(None);
        self.look_at_rooms();
        for handle in ready {
            self.deliver_pending_messages(&handle).await;
        }
    }
}

#[cfg(test)]
#[path = "reconnected_agents_tests.rs"]
mod tests;
