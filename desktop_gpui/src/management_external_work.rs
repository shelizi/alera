//! What the Host says about work of an external Agent, and the lines a card
//! shows of it. Classic's `ManagementExternalWorkLines` says the same.
use crate::management_bot_work::AssignmentState;
use chrono::{DateTime, Utc};
use serde_json::Value;

const SHOWN_RISK_FILES: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ExternalWork {
    pub number: Option<u64>,
    pub agent_name: String,
    pub claimed: bool,
    pub lease_expires_at: Option<String>,
    pub unread_messages: u64,
    /// `sending`, `sent`, `failed`, `uncertain` or `skipped`.
    pub wake: Option<String>,
    /// Changed build or script files, to check before running anything.
    pub risk_paths: Vec<String>,
    pub risk_paths_pending: bool,
    /// Commands it ran on this computer, and those that still run.
    pub commands: u64,
    pub running_commands: u64,
}

/// One command an external Agent ran. Its output is not kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalCommand {
    pub id: String,
    pub command: String,
    pub folder: String,
    pub state: &'static str,
    pub running: bool,
    pub exit_code: Option<i64>,
}

impl ExternalCommand {
    pub fn list(value: &Value) -> Vec<Self> {
        let items = value["items"].as_array().into_iter().flatten();
        items
            .filter_map(|item| {
                let text = |key: &str| item[key].as_str().unwrap_or_default().to_owned();
                let state = item["state"].as_str().unwrap_or_default();
                Some(Self {
                    id: item["commandId"].as_str()?.to_owned(),
                    command: text("command"),
                    folder: text("cwd"),
                    running: state == "running",
                    state: match state {
                        "running" => "Running",
                        "exited" => "Finished",
                        "stopped" => "Stopped",
                        "timedOut" => "Ran Out of Time",
                        "accessEnded" => "Stopped Because Access Ended",
                        "lost" => "Ended When Alera Restarted",
                        _ => "State Unknown",
                    },
                    exit_code: item["exitCode"].as_i64(),
                })
            })
            .collect()
    }
}

/// A text of the shared catalog with what fills it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    pub source: &'static str,
    pub values: Vec<(&'static str, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExternalLines {
    pub number: Option<u64>,
    pub agent_name: String,
    /// Whether the work is claimed or waits, while it is open.
    pub claim: Option<&'static str>,
    pub unread: Option<Said>,
    pub left: Option<Said>,
    /// The flag marks a warning.
    pub notes: Vec<(Said, bool)>,
}

fn said(source: &'static str) -> Said {
    Said {
        source,
        values: Vec::new(),
    }
}

impl ExternalWork {
    pub fn read(value: &Value) -> Option<Self> {
        let value = value.as_object()?;
        let field = |key: &str| value.get(key).unwrap_or(&Value::Null);
        let text = |key: &str| field(key).as_str().map(str::to_owned);
        Some(Self {
            number: field("number").as_u64(),
            agent_name: text("agentName").unwrap_or_default(),
            claimed: field("claimed") == true,
            lease_expires_at: text("leaseExpiresAt"),
            unread_messages: field("unreadMessages").as_u64().unwrap_or(0),
            wake: field("wake")["state"].as_str().map(str::to_owned),
            risk_paths: field("riskPaths")
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            risk_paths_pending: field("riskPathsPending") == true,
            commands: field("commands").as_u64().unwrap_or(0),
            running_commands: field("runningCommands").as_u64().unwrap_or(0),
        })
    }

    /// When the running claim ends, if there is one.
    fn lease(&self, state: AssignmentState) -> Option<DateTime<Utc>> {
        let until = self.lease_expires_at.as_deref()?;
        let until = DateTime::parse_from_rfc3339(until).ok()?;
        (state == AssignmentState::Running).then(|| until.with_timezone(&Utc))
    }

    /// Whether the time left changes without the Host saying so.
    pub fn is_counting(&self, state: AssignmentState, now: DateTime<Utc>) -> bool {
        self.claimed && self.lease(state).is_some_and(|until| until > now)
    }

    pub fn lines(&self, state: AssignmentState, now: DateTime<Utc>) -> ExternalLines {
        let open = matches!(
            state,
            AssignmentState::Preparing | AssignmentState::Running | AssignmentState::NeedsInput
        );
        // A claim that ran out since the Host was last asked is no claim.
        let lease = self.lease(state);
        let claimed = self.claimed && lease.is_none_or(|until| until > now);
        let mut notes = Vec::new();
        if open && !claimed {
            match self.wake.as_deref() {
                Some("queued" | "sending") => {
                    notes.push((said("Sending the wake message…"), false));
                }
                Some("failed" | "uncertain") => notes.push((
                    said("The wake message may not have arrived. Use Dispatch Now."),
                    true,
                )),
                _ => {}
            }
        }
        if self.risk_paths_pending {
            notes.push((said("Still checking which files it changed…"), false));
        }
        if !self.risk_paths.is_empty() {
            let mut files: Vec<String> = self
                .risk_paths
                .iter()
                .take(SHOWN_RISK_FILES)
                .cloned()
                .collect();
            if self.risk_paths.len() > SHOWN_RISK_FILES {
                files.push(format!("+{}", self.risk_paths.len() - SHOWN_RISK_FILES));
            }
            notes.push((
                Said {
                    source: "Changed build or script files, check them before running: {files}",
                    values: vec![("files", files.join(", "))],
                },
                true,
            ));
        }
        // Rounded up, so the last minute still says one.
        let minutes = lease
            .filter(|_| claimed)
            .map(|until| ((until - now).num_seconds() + 59) / 60)
            .filter(|minutes| *minutes > 0);
        ExternalLines {
            number: self.number,
            agent_name: self.agent_name.clone(),
            claim: open.then_some(if claimed {
                "Claimed"
            } else {
                "Waiting To Be Claimed"
            }),
            unread: (self.unread_messages > 0).then(|| Said {
                source: "Unread by the Agent: {count}",
                values: vec![("count", self.unread_messages.to_string())],
            }),
            left: minutes.map(|minutes| Said {
                source: "Taken back if there is no activity for {minutes} min.",
                values: vec![("minutes", minutes.to_string())],
            }),
            notes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2027-01-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn says_the_claim_the_time_left_and_risky_files() {
        let work = ExternalWork::read(&json!({"number":12,"agentName":"Dot","claimed":true,
            "leaseExpiresAt":"2027-01-01T10:25:00Z","unreadMessages":2,
            "riskPaths":["build.rs","Cargo.toml","makefile","a.sh"]}))
        .unwrap();
        let lines = work.lines(AssignmentState::Running, now());
        assert_eq!(lines.claim, Some("Claimed"));
        assert_eq!(lines.left.unwrap().values[0].1, "25");
        assert_eq!(
            lines.notes[0].0.values[0].1,
            "build.rs, Cargo.toml, makefile, +1"
        );
        assert!(work.is_counting(AssignmentState::Running, now()));
    }

    #[test]
    fn a_lease_that_ran_out_waits_to_be_claimed_again() {
        let work = ExternalWork::read(&json!({"claimed":true,
            "leaseExpiresAt":"2027-01-01T09:59:00Z","wake":{"state":"failed"}}))
        .unwrap();
        let lines = work.lines(AssignmentState::Running, now());
        assert_eq!(lines.claim, Some("Waiting To Be Claimed"));
        assert_eq!(lines.left, None);
        assert!(lines.notes[0].1);
        assert!(!work.is_counting(AssignmentState::Running, now()));
    }

    #[test]
    fn other_work_has_none() {
        assert_eq!(ExternalWork::read(&Value::Null), None);
    }
}
