//! Which models an Agent can be started with. Its own CLI says so, which takes
//! seconds, so the answer is kept for a while. A CLI that cannot say it leaves
//! what is generally known, and that list may miss some.
use super::ai_assist_command_execution::run_command_capture;
use super::ai_assist_requests::{model_discovery_plan, safe_ai_diagnostic_error};
use super::mobile_agent_terminal_requests::installed_agents;
use crate::management_agent::known_options;
use crate::terminal_host::host_error::{HostError, HostResult};
use alera_core::managed_agent_launch::{listed_model_id, valid_launch_model};
use alera_core::management_acp::ManagementProvider;
use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const KEEP: Duration = Duration::from_secs(10 * 60);
const TRY_AGAIN: Duration = Duration::from_secs(30);
const ASK_SECONDS: u64 = 20;
const MAX_MODELS: usize = 1000;
const MAX_NAMED: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Model {
    pub id: String,
    pub name: String,
    /// The levels this model takes, when its Agent tells.
    pub efforts: Option<Vec<String>>,
    /// What Devin says about the price, such as `Free`.
    pub cost: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Offered {
    pub models: Vec<Model>,
    /// The Agent takes no other model.
    pub complete: bool,
    /// Why the Agent did not say it itself.
    pub problem: Option<String>,
}

fn model(id: &str, name: &str) -> Model {
    Model {
        id: id.into(),
        name: name.trim().into(),
        efforts: None,
        cost: None,
    }
}

/// Aliases that stay the same while the models behind them change.
fn generally_known(agent: &str) -> Vec<Model> {
    let known: &[(&str, &str)] = match agent {
        "claude" => &[("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")],
        "copilot" => &[("auto", "Auto")],
        _ => &[],
    };
    known.iter().map(|(id, name)| model(id, name)).collect()
}

/// What the Agent offered in a chat of a Bot, where it uses the same names.
fn seen_in_chats(runtime: &std::path::Path, agent: &str) -> Vec<Model> {
    let provider = match agent {
        "claude" => ManagementProvider::Claude,
        "codex" => ManagementProvider::Codex,
        "vibe" => ManagementProvider::Vibe,
        _ => return Vec::new(),
    };
    known_options::read(&runtime.join("chat"), provider)
        .iter()
        .find(|option| known_options::is_model(option))
        .into_iter()
        .flat_map(|option| &option.options)
        .map(|choice| model(&choice.value, &choice.name))
        .collect()
}

fn tidy(models: impl IntoIterator<Item = Model>) -> Vec<Model> {
    let mut kept: Vec<Model> = Vec::new();
    for model in models {
        if kept.len() < MAX_MODELS
            && valid_launch_model(&model.id)
            && !kept.iter().any(|old| old.id == model.id)
        {
            kept.push(model);
        }
    }
    kept
}

fn parse(agent: &str, output: &str) -> Vec<Model> {
    let json = || serde_json::from_str::<Value>(output).unwrap_or_default();
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let bullet = |line: &str| {
        let line = line.trim();
        let line = line.strip_prefix("* ").or_else(|| line.strip_prefix("- "));
        line.map(|id| id.trim_end_matches(" (default)").trim().to_owned())
    };
    let same = |id: String| Some(model(&id, &id));
    let models: Vec<Model> = match agent {
        "codex" => {
            let of = |row: &Value| {
                let id = text(&row["slug"]).filter(|_| row["visibility"] != "hide")?;
                let name = text(&row["display_name"]).unwrap_or_else(|| id.clone());
                let levels = row["supported_reasoning_levels"].as_array().map(|levels| {
                    let levels = levels.iter();
                    levels.filter_map(|level| text(&level["effort"])).collect()
                });
                Some(Model {
                    efforts: levels,
                    ..model(&id, &name)
                })
            };
            let list = json()["models"].take();
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(of)
                .collect()
        }
        "fx" => {
            let list = json()["models"].take();
            let ids = list.as_array().into_iter().flatten();
            ids.filter_map(|row| same(text(&row["id"])?)).collect()
        }
        _ => output
            .lines()
            .filter_map(|line| match agent {
                "cursor" => {
                    let (id, name) = line.trim().split_once(" - ")?;
                    let name = name.trim_end_matches(" (default)");
                    Some(model(id.trim(), name.trim_end_matches(" (current)")))
                }
                "grok" => same(bullet(line)?),
                "agy" => {
                    let line = bullet(line).unwrap_or_else(|| line.trim().to_owned());
                    let name = line.split_once('\t').map_or(line.as_str(), |(_, name)| name);
                    Some(model(listed_model_id(&line), name))
                }
                "pi" => {
                    // provider, model, context, tokens, thinking, images
                    let parts: Vec<_> = line.split_whitespace().collect();
                    let answers = parts.get(4..6)?;
                    let row = answers.iter().all(|part| ["yes", "no"].contains(part));
                    same(format!("{}/{}", parts[0], parts[1])).filter(|_| row)
                }
                "devin" => {
                    let (id, rest) = line.strip_prefix("  ")?.split_once("  ")?;
                    let (name, notes) = rest.split_once("  [")?;
                    let notes = notes.trim_end().trim_end_matches(']').split(", ");
                    let cost: Vec<&str> = notes
                        .filter(|note| !note.ends_with("context") && *note != "default")
                        .collect();
                    Some(Model {
                        cost: (!cost.is_empty()).then(|| cost.join(", ")),
                        ..model(id.trim(), name)
                    })
                }
                _ => same(line.trim().to_owned()),
            })
            .collect(),
    };
    tidy(models)
}

/// Claude Code starts with any name and only fails at the first message.
fn may_be_claude(model: &str) -> bool {
    const ALIASES: [&str; 7] = [
        "opus", "sonnet", "haiku", "fable", "best", "default", "opusplan",
    ];
    let alias = model.strip_suffix("[1m]").unwrap_or(model);
    ALIASES.contains(&alias) || model.contains("claude")
}

impl Offered {
    fn names(&self) -> String {
        let shown: Vec<_> = self.models.iter().map(|model| model.id.as_str()).collect();
        match shown.len().checked_sub(MAX_NAMED) {
            Some(more @ 1..) => format!("{} and {more} more", shown[..MAX_NAMED].join(", ")),
            _ => shown.join(", "),
        }
    }

    /// A note when nobody could tell whether the model exists. What certainly
    /// does not work is refused, with what does.
    pub fn check(
        &self,
        agent: &str,
        name: &str,
        id: &str,
        effort: Option<&str>,
    ) -> Result<Option<String>, String> {
        let Some(model) = self.models.iter().find(|model| model.id == id) else {
            if self.complete || agent == "claude" && !may_be_claude(id) {
                let refused = format!("{name} does not offer the model {id}.");
                return Err(match self.names() {
                    names if names.is_empty() => refused,
                    names => format!("{refused} It offers: {names}."),
                });
            }
            return Ok(Some(match &self.problem {
                Some(problem) => format!(
                    "Alera could not check whether {name} has the model {id}: {problem}. Look at its Terminal."
                ),
                None => format!(
                    "{name} does not tell which models it has, so {id} was not checked. Look at its Terminal."
                ),
            }));
        };
        match (&model.efforts, effort) {
            (Some(levels), Some(effort)) if !levels.iter().any(|level| level == effort) => {
                Err(if levels.is_empty() {
                    format!("The model {id} has no thinking levels to choose from.")
                } else {
                    format!(
                        "The model {id} does not take the thinking level {effort}. It takes: {}.",
                        levels.join(", ")
                    )
                })
            }
            _ => Ok(None),
        }
    }

    pub fn view(&self) -> Value {
        let of = |model: &Model| {
            let mut row = json!({"id":model.id,"name":model.name});
            if let Some(efforts) = &model.efforts {
                row["efforts"] = json!(efforts);
            }
            row
        };
        json!({"models":self.models.iter().map(of).collect::<Vec<_>>(),
            "complete":self.complete,"problem":self.problem})
    }
}

/// Shared with the tasks that ask, so the Host itself never waits.
#[derive(Clone, Default)]
pub(super) struct AgentModels {
    known: Arc<Mutex<HashMap<String, (Instant, Offered)>>>,
    asking: Arc<tokio::sync::Mutex<()>>,
}

impl AgentModels {
    pub fn remember(&self, agent: &str, offered: Offered) {
        let mut known = self.known.lock().unwrap();
        known.insert(agent.into(), (Instant::now(), offered));
    }

    /// What was found last, however long ago.
    pub fn last(&self, agent: &str) -> Option<Offered> {
        let known = self.known.lock().unwrap();
        known.get(agent).map(|(_, offered)| offered.clone())
    }

    pub fn fresh(&self, agent: &str) -> Option<Offered> {
        let known = self.known.lock().unwrap();
        let (at, offered) = known.get(agent)?;
        let keep = if offered.problem.is_some() {
            TRY_AGAIN
        } else {
            KEEP
        };
        (at.elapsed() < keep).then(|| offered.clone())
    }

    pub async fn find(&self, store: &RuntimeStore, runtime: PathBuf, agent: &str) -> Offered {
        if let Some(known) = self.fresh(agent) {
            return known;
        }
        let _one_at_a_time = self.asking.lock().await;
        if let Some(known) = self.fresh(agent) {
            return known;
        }
        let asked = match model_discovery_plan(agent) {
            Ok(_) => ask(store, &runtime, agent).await.map(Some),
            Err(_) => Ok(None),
        };
        let offered = match asked {
            Ok(Some(models)) => Offered {
                models,
                complete: true,
                problem: None,
            },
            other => {
                let (folder, of) = (runtime, agent.to_owned());
                let seen = tokio::task::spawn_blocking(move || seen_in_chats(&folder, &of));
                let seen = seen.await.unwrap_or_default();
                // The last complete answer is better than nothing.
                let before = self.last(agent).unwrap_or_default().models;
                let all = seen.into_iter().chain(before).chain(generally_known(agent));
                Offered {
                    models: tidy(all),
                    complete: false,
                    problem: other.err(),
                }
            }
        };
        self.remember(agent, offered.clone());
        offered
    }
}

async fn ask(
    store: &RuntimeStore,
    runtime: &std::path::Path,
    agent: &str,
) -> Result<Vec<Model>, String> {
    let said = |error: HostError| {
        tracing::warn!("the models of an Agent are unknown: {error}");
        safe_ai_diagnostic_error(&error).to_owned()
    };
    let mut plan = model_discovery_plan(agent).map_err(said)?;
    let found = installed_agents(store, Some(agent)).await.map_err(said)?;
    let (_, path, _) = found.into_iter().next().ok_or("it is not installed")?;
    plan.binary = path;
    let output = run(plan, runtime).await.map_err(said)?;
    let models = parse(agent, &output);
    if models.is_empty() {
        return Err("it listed no models, so it may not be signed in".into());
    }
    Ok(models)
}

async fn run(
    plan: super::ai_assist_requests::AiAssistCommandPlan,
    runtime: &std::path::Path,
) -> HostResult<String> {
    // It has no project to read there.
    let folder = runtime.join("agent-models");
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(|error| HostError::state(error.to_string()))?;
    let (_keep, cancel) = oneshot::channel();
    let output = run_command_capture(plan, &folder.to_string_lossy(), ASK_SECONDS, cancel).await?;
    Ok(output.stdout)
}

#[cfg(test)]
#[path = "agent_models_tests.rs"]
mod tests;
