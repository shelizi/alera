//! Compares this computer, the shared version and the version both had last.
use super::document::{checks, empty, Item, AGENT, ASKS_FIRST, ITEMS, PURPOSE};
use alera_core::runtime::{LeadAgent, LeadAgentPreference, LeadSettingsChange};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Side {
    Local,
    Shared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Change {
    /// The server does not have it.
    NotShared,
    Here,
    Elsewhere,
    /// Both sides changed it, or nobody knows who did.
    Both,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Difference {
    pub id: &'static str,
    pub local: Value,
    pub shared: Value,
    pub change: Change,
    /// None when only the user can decide.
    pub suggested: Option<Side>,
    /// Taking the shared value changes what an Agent may do.
    pub confirm: bool,
}

fn difference(item: Item, local: &Value, shared: &Value, base: &Value) -> Option<Difference> {
    let mine = item.of(local)?;
    let theirs = item.of(shared);
    let last = item.of(base);
    let (change, suggested) = match theirs {
        // It stays off the server when it was kept off before.
        None if base.is_object() && last.is_none() => (Change::NotShared, Some(Side::Shared)),
        None => (Change::NotShared, Some(Side::Local)),
        Some(theirs) if item.same(mine, theirs) => return None,
        Some(theirs) => match last {
            Some(last) if item.same(mine, last) => (Change::Elsewhere, Some(Side::Shared)),
            Some(last) if item.same(theirs, last) => (Change::Here, Some(Side::Local)),
            // What a user wrote comes before a default.
            None if item.is_default(mine) => (Change::Elsewhere, Some(Side::Shared)),
            None if item.is_default(theirs) => (Change::Here, Some(Side::Local)),
            _ => (Change::Both, None),
        },
    };
    let confirm = theirs.is_some_and(|theirs| match item.id {
        PURPOSE => true,
        ASKS_FIRST => *mine == json!(true) && *theirs == json!(false),
        _ => false,
    });
    Some(Difference {
        id: item.id,
        local: mine.clone(),
        shared: theirs.cloned().unwrap_or(Value::Null),
        change,
        suggested,
        confirm,
    })
}

/// `base` is null before the first sync.
pub(crate) fn differences(local: &Value, shared: &Value, base: &Value) -> Vec<Difference> {
    let of = |item: &Item| difference(*item, local, shared, base);
    ITEMS.iter().filter_map(of).collect()
}

/// What the user decided in the review.
#[derive(Clone, Debug, Default)]
pub(crate) struct Decision {
    pub choices: BTreeMap<String, Side>,
    /// The user saw the purpose and what was found in it.
    pub share_purpose: bool,
    pub confirmed: BTreeSet<String>,
}

#[derive(Debug)]
pub(crate) struct Outcome {
    /// For this computer. `agent`, `base` and `pending` are left to the caller.
    pub change: LeadSettingsChange,
    pub agent: Option<LeadAgent>,
    /// The next shared version.
    pub document: Value,
}

/// `head` is the newest shared version, and `shared` the one that was
/// reviewed, which is an older one when the user goes back.
pub(crate) fn decide(
    local: &Value,
    head: &Value,
    shared: &Value,
    base: &Value,
    decision: &Decision,
) -> Result<Outcome> {
    let mut document = if head.is_null() {
        empty()
    } else {
        head.clone()
    };
    if local["lead"].is_object() && document["lead"].is_null() {
        let id = shared["lead"]["id"]
            .as_str()
            .or(local["lead"]["id"].as_str());
        let id = id.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
        document["lead"] = json!({"id":id});
    }
    let mut change = LeadSettingsChange::default();
    let mut agent = None;
    let known: Vec<Difference> = differences(local, shared, base);
    ensure!(
        decision
            .choices
            .keys()
            .all(|id| known.iter().any(|known| known.id == id)),
        "The settings changed. Review them again."
    );
    for item in ITEMS {
        let Some(found) = known.iter().find(|known| known.id == item.id) else {
            // Going back also covers what is equal here but newer on the server.
            if let Some(value) = item.of(shared) {
                item.put(&mut document, value.clone());
            }
            continue;
        };
        let side = decision.choices.get(item.id).copied();
        let side = side.with_context(|| format!("Choose a side for {} first.", item.id))?;
        match side {
            Side::Local if item.id == PURPOSE && !decision.share_purpose => {}
            Side::Local => item.put(&mut document, found.local.clone()),
            Side::Shared if item.of(shared).is_none() => {}
            Side::Shared => {
                if found.confirm && !decision.confirmed.contains(item.id) {
                    bail!("Confirm the change of {} first.", item.id);
                }
                item.put(&mut document, found.shared.clone());
                if item.id == AGENT {
                    agent = Some(LeadAgent::deserialize(&found.shared)?);
                } else {
                    take(&mut change, item.id, &found.shared)?;
                }
            }
        }
    }
    let id = document["lead"]["id"].as_str().map(str::to_owned);
    change.sync_id = id.filter(|_| local["lead"].is_object());
    Ok(Outcome {
        change,
        agent,
        document,
    })
}

fn take(change: &mut LeadSettingsChange, id: &str, value: &Value) -> Result<()> {
    let text = || value.as_str().map(str::to_owned);
    match id {
        "name" => change.name = text(),
        PURPOSE => change.purpose = text(),
        "avatar" => change.avatar = Some(text()),
        "pinned" => change.pinned = value.as_bool(),
        ASKS_FIRST => change.asks_first = value.as_bool(),
        "undo" => change.undo = value.as_bool(),
        "liveReplies" => change.live_replies = value.as_bool(),
        "wakesADay" => change.wakes_a_day = value.as_i64(),
        "automaticChecks" => change.automatic_checks = checks(value),
        _ => bail!("Unknown setting."),
    }
    Ok(())
}

/// Whether this computer can start what the user wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Readiness {
    Ready,
    AgentMissing,
    ModelMissing,
}

/// What the user wants for the lead, as far as this computer can tell. An
/// Agent that only stands in for a missing one is never taken for a wish, or
/// one computer would change all others.
pub(crate) fn wanted_agent(
    preference: Option<&LeadAgentPreference>,
    in_use: Option<&LeadAgent>,
    ready: impl Fn(&LeadAgent) -> Readiness,
) -> Option<LeadAgent> {
    let Some(preference) = preference else {
        return in_use.cloned();
    };
    let own_choice = in_use.is_some() && in_use != preference.seen.as_ref();
    if own_choice && ready(&preference.wanted) == Readiness::Ready {
        return in_use.cloned();
    }
    Some(preference.wanted.clone())
}
