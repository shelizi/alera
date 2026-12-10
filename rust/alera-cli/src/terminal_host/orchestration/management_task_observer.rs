//! Conservative native Codex turn observation. A Stop never proves work success.
use super::agent_presence::ManagementInputPermit;
use crate::management_actions::AgentInputTarget;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const START_LIMIT: Duration = Duration::from_secs(45);
const TURN_LIMIT: Duration = Duration::from_secs(24 * 60 * 60);
const SEEN_LIMIT: usize = 32;

#[derive(Debug, Clone)]
pub(crate) struct ObservedNativeTurn {
    pub handle: String,
    pub instance: u64,
    pub workspace: String,
    pub tab: String,
    pub activation: String,
    pub native_session: String,
    pub native_turn: String,
    pub source: PathBuf,
    pub at: DateTime<Utc>,
    pub kind: NativeTurnKind,
}
#[derive(Debug, Clone)]
pub(crate) enum NativeTurnKind {
    Prompt(String),
    Stop {
        interrupted: bool,
        report: Option<String>,
    },
}
#[derive(Debug, Clone)]
pub(crate) struct TaskObservationUpdate {
    pub generation: String,
    pub action_id: String,
    pub evidence: Value,
}
#[derive(Debug)]
struct Started {
    session: String,
    turn: String,
    source: PathBuf,
    at: DateTime<Utc>,
    ended: Option<(DateTime<Utc>, bool, Option<String>)>,
}
#[derive(Debug)]
struct Pending {
    generation: String,
    action: String,
    target: AgentInputTarget,
    prompt: String,
    permit: ManagementInputPermit,
    armed: Instant,
    acknowledged: bool,
    started: Option<Started>,
}
impl Pending {
    fn update(&self) -> Option<TaskObservationUpdate> {
        if !self.acknowledged {
            return None;
        }
        let start = self.started.as_ref()?;
        let (status, ended_at, excerpt, truncated) = match &start.ended {
            None => ("startObserved", None, None, false),
            Some((at, interrupted, report)) => {
                let (excerpt, truncated) = bounded_report(report.as_deref());
                (
                    if *interrupted {
                        "interrupted"
                    } else {
                        "turnEnded"
                    },
                    Some(*at),
                    excerpt,
                    truncated,
                )
            }
        };
        Some(TaskObservationUpdate {
            generation: self.generation.clone(),
            action_id: self.action.clone(),
            evidence: json!({"provider":"codex","sessionId":self.target.session_id,
                "sessionInstanceId":self.target.session_instance_id,"workspaceId":self.target.workspace.workspace_id,
                "tabId":self.target.tab_id,"conversationId":self.target.conversation_id,
                "nativeSessionId":start.session,"nativeTurnId":start.turn,"promptMatched":true,
                "startedAt":start.at,"endedAt":ended_at,"status":status,
                "reportExcerpt":excerpt,"reportTruncated":truncated,"taskSuccessVerified":false}),
        })
    }
    fn matches(&self, event: &ObservedNativeTurn) -> bool {
        self.target.session_id == event.handle
            && self.target.session_instance_id == event.instance
            && self.target.workspace.workspace_id == event.workspace
            && self.target.tab_id == event.tab
            && self.target.conversation_id == event.activation
    }
}
fn bounded_report(report: Option<&str>) -> (Option<String>, bool) {
    let Some(report) = report else {
        return (None, false);
    };
    let mut out = String::new();
    let mut truncated = false;
    for ch in report.chars() {
        if ch.is_control() && !matches!(ch, '\n' | '\t') {
            continue;
        }
        if out.len() + ch.len_utf8() > 4096 {
            truncated = true;
            break;
        }
        out.push(ch);
    }
    if out.trim().is_empty() {
        (None, truncated)
    } else {
        (Some(out), truncated)
    }
}
#[derive(Debug, Default)]
pub(crate) struct ManagementTaskObserver {
    pending: HashMap<String, Pending>,
    seen: HashMap<String, VecDeque<(String, String)>>,
}
impl ManagementTaskObserver {
    pub(crate) fn arm(
        &mut self,
        target: AgentInputTarget,
        generation: &str,
        action: &str,
        text: &str,
        permit: ManagementInputPermit,
    ) {
        self.invalidate(&target.session_id);
        if target.provider != "codex" {
            return;
        }
        let prompt =
            super::agent_prompt_injection::sanitize_agent_prompt_text(&text.replace("\r\n", "\n"));
        self.pending.insert(
            target.session_id.clone(),
            Pending {
                generation: generation.into(),
                action: action.into(),
                target,
                prompt,
                permit,
                armed: Instant::now(),
                acknowledged: false,
                started: None,
            },
        );
    }
    pub(crate) fn invalidate(&mut self, handle: &str) {
        self.pending.remove(handle);
    }
    pub(crate) fn remove(&mut self, handle: &str) {
        self.invalidate(handle);
        self.seen.remove(handle);
    }
    pub(crate) fn retain(&mut self, mut enabled: impl FnMut(&str) -> bool) {
        self.pending
            .retain(|handle, p| enabled(handle) && p.armed.elapsed() < TURN_LIMIT);
        self.seen.retain(|handle, _| enabled(handle));
    }
    pub(crate) fn wants_proof(&self, handle: &str) -> bool {
        self.pending.contains_key(handle)
    }
    pub(crate) fn remember_turn(&mut self, handle: &str, session: &str, turn: &str) {
        let seen = self.seen.entry(handle.to_owned()).or_default();
        if !seen.iter().any(|(s, t)| s == session && t == turn) {
            if seen.len() >= SEEN_LIMIT {
                seen.pop_front();
            }
            seen.push_back((session.to_owned(), turn.to_owned()));
        }
    }
    pub(crate) fn observe(&mut self, event: ObservedNativeTurn) -> Option<TaskObservationUpdate> {
        let seen = self.seen.get(&event.handle).is_some_and(|rows| {
            rows.iter()
                .any(|(s, t)| s == &event.native_session && t == &event.native_turn)
        });
        self.remember_turn(&event.handle, &event.native_session, &event.native_turn);
        let mut p = self.pending.remove(&event.handle)?;
        if !p.matches(&event) || p.armed.elapsed() >= TURN_LIMIT {
            return None;
        }
        match event.kind {
            NativeTurnKind::Prompt(text) => {
                if let Some(start) = &p.started {
                    if start.session != event.native_session
                        || start.turn != event.native_turn
                        || start.source != event.source
                    {
                        return None;
                    }
                    self.pending.insert(event.handle, p);
                    return None;
                }
                if seen
                    || !p.permit.submit_started()
                    || p.armed.elapsed() >= START_LIMIT
                    || event.at < p.target.state_started_at
                    || text.replace("\r\n", "\n") != p.prompt
                {
                    return None;
                }
                p.started = Some(Started {
                    session: event.native_session,
                    turn: event.native_turn,
                    source: event.source,
                    at: event.at,
                    ended: None,
                });
            }
            NativeTurnKind::Stop {
                interrupted,
                report,
            } => {
                let Some(start) = p.started.as_mut() else {
                    self.pending.insert(event.handle, p);
                    return None;
                };
                if start.session != event.native_session
                    || start.turn != event.native_turn
                    || start.source != event.source
                    || event.at < start.at
                    || start.ended.is_some()
                {
                    self.pending.insert(event.handle, p);
                    return None;
                }
                start.ended = Some((event.at, interrupted, report));
            }
        }
        let update = p.update();
        if !p.acknowledged || p.started.as_ref().is_none_or(|s| s.ended.is_none()) {
            self.pending.insert(event.handle, p);
        }
        update
    }
    pub(crate) fn acknowledge(
        &mut self,
        handle: &str,
        generation: &str,
        action: &str,
        success: bool,
    ) -> Option<TaskObservationUpdate> {
        let mut p = self.pending.remove(handle)?;
        if p.generation != generation || p.action != action {
            self.pending.insert(handle.to_owned(), p);
            return None;
        }
        if !success || !p.permit.submit_started() {
            return None;
        }
        p.acknowledged = true;
        let update = p.update();
        if p.started.as_ref().is_none_or(|s| s.ended.is_none()) {
            self.pending.insert(handle.to_owned(), p);
        }
        update
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_actions::WorkspaceTarget;
    fn target() -> AgentInputTarget {
        AgentInputTarget {
            workspace: WorkspaceTarget {
                workspace_id: "w".into(),
                instance_id: "workspace-instance".into(),
                project_id: "p".into(),
                host_id: "host".into(),
                name: "work".into(),
                path: "local".into(),
                branch: None,
            },
            session_id: "pty".into(),
            tab_id: "tab".into(),
            session_instance_id: 42,
            provider: "codex".into(),
            conversation_id: "activation".into(),
            state_started_at: Utc::now() - chrono::Duration::seconds(1),
        }
    }
    fn event(turn: &str, kind: NativeTurnKind) -> ObservedNativeTurn {
        ObservedNativeTurn {
            handle: "pty".into(),
            instance: 42,
            workspace: "w".into(),
            tab: "tab".into(),
            activation: "activation".into(),
            native_session: "native".into(),
            native_turn: turn.into(),
            source: "rollout".into(),
            at: Utc::now(),
            kind,
        }
    }
    fn prompt(turn: &str, text: &str) -> ObservedNativeTurn {
        event(turn, NativeTurnKind::Prompt(text.into()))
    }
    fn stop(turn: &str) -> ObservedNativeTurn {
        event(
            turn,
            NativeTurnKind::Stop {
                interrupted: false,
                report: Some("Final reply".into()),
            },
        )
    }
    #[test]
    fn management_task_observer_requires_submission_matching_turn_and_ack() {
        let mut o = ManagementTaskObserver::default();
        let permit = ManagementInputPermit::new();
        o.arm(target(), "gen", "act", "Build it", permit.clone());
        assert!(o.observe(prompt("early", "Build it")).is_none());
        assert!(!o.wants_proof("pty"));
        o.arm(target(), "gen", "act", "Build it", permit.clone());
        permit.mark_submit_started();
        assert!(o.observe(prompt("early", "Build it")).is_none());
        assert!(!o.wants_proof("pty"));
        o.arm(target(), "gen", "act", "Build it", permit.clone());
        assert!(o.observe(prompt("new", "Build it")).is_none());
        assert!(o.observe(stop("foreign")).is_none());
        assert!(o.observe(stop("new")).is_none());
        let evidence = o.acknowledge("pty", "gen", "act", true).unwrap().evidence;
        assert_eq!(evidence["status"], "turnEnded");
        assert_eq!(evidence["reportExcerpt"], "Final reply");
        assert_eq!(evidence["taskSuccessVerified"], false);
        assert!(!o.wants_proof("pty"));
    }
    #[test]
    fn management_task_observer_rejects_competing_input_and_wrong_source() {
        let mut o = ManagementTaskObserver::default();
        let permit = ManagementInputPermit::new();
        o.arm(target(), "gen", "act", "Build it", permit.clone());
        permit.mark_submit_started();
        assert!(o.acknowledge("pty", "gen", "act", true).is_none());
        assert_eq!(
            o.observe(prompt("new", "Build it")).unwrap().evidence["status"],
            "startObserved"
        );
        let mut wrong = stop("new");
        wrong.source = "foreign".into();
        assert!(o.observe(wrong).is_none());
        o.invalidate("pty");
        assert!(o.observe(stop("new")).is_none());
        o.arm(target(), "gen", "act2", "Build it", permit.clone());
        assert!(o.observe(prompt("other", "Different text")).is_none());
        assert!(!o.wants_proof("pty"));
        o.arm(target(), "gen", "act3", "Build it", permit.clone());
        assert!(o.observe(prompt("third", "Build it")).is_none());
        assert!(o.acknowledge("pty", "gen", "act3", false).is_none());
        assert!(o.observe(stop("third")).is_none());
    }
}
