//! Which projects and profiles another computer may use, and which profiles
//! need a separate consent because their Agent asks for less.
use super::{visible, PeerAccess};
use crate::terminal_host::server::{custom_executable, dispatch_profiles_now};
use alera_core::agent_descriptor::agent_descriptor;
use alera_core::runtime::{AgentProfile, AgentProfileLaunchMode, PeerAccessSettings, PeerSource};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

const MAX_ITEMS: usize = 500;
const MAX_TEXT: usize = 256;

/// Modes that act without a question in a part of the cases. The risk score of
/// a profile leaves them out, but nobody sits before an Agent that another
/// computer started. The third value is what the apps explain.
const UNASKED_MODES: &[(&str, &str, &str)] = &[
    ("permissionMode", "auto", "smartApprove"),
    ("permissionMode", "autoReview", "smartApprove"),
    ("permissionMode", "acceptEdits", "acceptEdits"),
    ("permissionMode", "accept-edits", "acceptEdits"),
    ("approvalPolicy", "accept-edits", "acceptEdits"),
    ("mode", "accept-edits", "acceptEdits"),
];

/// Everything in a profile that lets its Agent act without a question, or
/// about which Alera cannot tell. Empty when the Agent asks as usual.
pub(crate) fn profile_risks(profile: &AgentProfile) -> BTreeSet<String> {
    let Some(agent) = agent_descriptor(&profile.agent_type) else {
        return BTreeSet::from(["unknownAgent".into()]);
    };
    if profile.launch_mode == AgentProfileLaunchMode::Command {
        // The line can hold any option. Another line needs a new consent.
        let hash = hex::encode(Sha256::digest(&profile.command));
        return BTreeSet::from([format!("command:{}", &hash[..16])]);
    }
    let mut risks = BTreeSet::new();
    // It may be a wrapper that never asks. Another path needs a new consent.
    if let Some(path) = custom_executable(profile) {
        let hash = hex::encode(Sha256::digest(path));
        risks.insert(format!("customExecutable:{}", &hash[..16]));
    }
    // These have no setting that Alera knows for asking before they act.
    if agent.risk_rules.is_empty() || agent.id == "pi" {
        risks.insert("noKnownApprovals".into());
    }
    let config = profile.managed_config.as_ref();
    for (key, mode, marker) in UNASKED_MODES {
        // Devin calls the mode that asks before every change "auto".
        let asks = agent.id == "devin" && *mode == "auto";
        let chosen = config.and_then(|c| c.get(*key)).and_then(Value::as_str);
        if chosen == Some(*mode) && !asks {
            risks.insert((*marker).into());
        }
    }
    for rule in agent.risk_rules {
        let value = config.and_then(|c| c.get(rule.key));
        let matches = match (rule.expected_bool, rule.expected_str) {
            (Some(expected), _) => value == Some(&Value::Bool(expected)),
            (_, Some(expected)) => value.and_then(Value::as_str) == Some(expected),
            _ => value.is_some(),
        };
        if matches {
            risks.insert(rule.marker.into());
        }
    }
    risks
}

/// The user agreed to every risk the profile has now.
pub(crate) fn profile_allowed(settings: &PeerAccessSettings, profile: &AgentProfile) -> bool {
    match settings.profiles.get(&profile.id) {
        Some(agreed) => profile_risks(profile).is_subset(agreed),
        // One that acts without asking always needs its own consent.
        None => settings.all_agents && profile_risks(profile).is_empty(),
    }
}

fn within(limit: Option<&BTreeSet<String>>, id: &str) -> bool {
    limit.is_none_or(|ids| ids.contains(id))
}

/// Names only: no path, command, branch or address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Catalog {
    pub projects: Vec<CatalogProject>,
    pub profiles: Vec<CatalogProfile>,
    pub max_concurrent: u32,
    pub daily_limit: u32,
    /// More projects are allowed than one list carries.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more_projects: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogProject {
    pub id: String,
    pub name: String,
    pub worktrees: Vec<CatalogWorktree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogWorktree {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CatalogProfile {
    pub id: String,
    pub name: String,
    pub agent_type: String,
}

impl Catalog {
    /// What another computer sent is stored and shown, so nothing in its names
    /// may hide or reorder text.
    pub(crate) fn cleaned_from_other(mut self) -> Option<Self> {
        if !self.is_reasonable() {
            return None;
        }
        for project in &mut self.projects {
            project.name = visible(&project.name);
            for worktree in &mut project.worktrees {
                worktree.name = visible(&worktree.name);
            }
        }
        for profile in &mut self.profiles {
            profile.name = visible(&profile.name);
        }
        Some(self)
    }

    /// An ID goes back as it came, so one with hidden characters is refused.
    fn is_reasonable(&self) -> bool {
        let short = |texts: &[&str]| texts.iter().all(|text| text.len() <= MAX_TEXT);
        let plain = |id: &str| visible(id) == id;
        self.projects.len() <= MAX_ITEMS
            && self.profiles.len() <= MAX_ITEMS
            && self.projects.iter().all(|p| {
                short(&[&p.id, &p.name])
                    && plain(&p.id)
                    && p.worktrees.len() <= MAX_ITEMS
                    && p.worktrees
                        .iter()
                        .all(|w| short(&[&w.id, &w.name]) && plain(&w.id))
            })
            && self.profiles.iter().all(|p| {
                short(&[&p.id, &p.name, &p.agent_type]) && plain(&p.id) && plain(&p.agent_type)
            })
    }
}

fn shorten(text: String) -> String {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

impl PeerAccess {
    /// Both the settings and the limit of this source have to allow an entry.
    pub(crate) async fn catalog(&self, source: &PeerSource) -> anyhow::Result<Catalog> {
        let Some(settings) = self.settings().await else {
            anyhow::bail!("closed");
        };
        let mut projects = Vec::new();
        let mut more_projects = false;
        for project in self.store.list_projects().await? {
            if !settings.offers_project(&project.id)
                || !within(source.project_ids.as_ref(), &project.id)
            {
                continue;
            }
            if projects.len() == MAX_ITEMS {
                more_projects = true;
                break;
            }
            let worktrees = self.store.list_workspaces(&project.id).await?;
            projects.push(CatalogProject {
                id: project.id,
                name: shorten(project.name),
                worktrees: worktrees
                    .into_iter()
                    .take(MAX_ITEMS)
                    .map(|w| CatalogWorktree {
                        id: w.id,
                        name: shorten(w.name),
                    })
                    .collect(),
            });
        }
        // The installed CLIs can be allowed too, with the same consent.
        let profiles = dispatch_profiles_now(&self.store)
            .await
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(Catalog {
            more_projects,
            projects,
            profiles: profiles
                .into_iter()
                .filter(|p| {
                    profile_allowed(&settings, p) && within(source.profile_ids.as_ref(), &p.id)
                })
                .take(MAX_ITEMS)
                .map(|p| CatalogProfile {
                    id: p.id,
                    name: shorten(p.name),
                    agent_type: p.agent_type,
                })
                .collect(),
            max_concurrent: settings.max_concurrent,
            daily_limit: settings.daily_limit,
        })
    }
}

#[cfg(test)]
#[path = "scope_executable_tests.rs"]
mod executable_tests;
