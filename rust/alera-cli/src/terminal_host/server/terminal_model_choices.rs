//! What the model menu of an Agent Terminal offers, and what the Agent itself
//! shows as its present setting.
//!
//! Antigravity and Devin list every thinking level as a model of its own, but
//! their menus have one row per model. The levels are joined here, so that a
//! level is chosen in one place only.
use super::agent_models::{Model, Offered};
use serde_json::{json, Value};

/// From the least to the most thinking, as every menu orders them.
const LEVELS: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];
/// Variants of Devin that cost more. Alera never turns one of them on.
const DEVIN_EXTRAS: &[&str] = &["priority", "lightning", "fast"];

#[derive(Debug, Clone, PartialEq, Eq)]
struct Variant {
    id: String,
    level: Option<&'static str>,
    cost: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choice {
    pub id: String,
    pub name: String,
    pub efforts: Option<Vec<String>>,
    variants: Vec<Variant>,
}

fn plain(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn same_name(one: &str, other: &str) -> bool {
    let one = plain(one);
    !one.is_empty() && one == plain(other)
}

pub(super) fn level_of(label: &str) -> Option<&'static str> {
    let label = plain(label);
    if label == "extrahigh" {
        return Some("xhigh");
    }
    LEVELS.iter().copied().find(|level| *level == label)
}

pub(super) fn level_rank(level: &str) -> Option<usize> {
    LEVELS.iter().position(|known| *known == level)
}

fn is_free(cost: Option<&str>) -> bool {
    cost.is_some_and(|cost| cost.eq_ignore_ascii_case("free"))
}

/// `GPT-6 Luna Extra High` is `GPT-6 Luna` with `xhigh`.
fn split_words(name: &str) -> Option<(String, &'static str)> {
    let words: Vec<&str> = name.split_whitespace().collect();
    [2, 1].into_iter().find_map(|count| {
        let at = words.len().checked_sub(count).filter(|at| *at > 0)?;
        Some((words[..at].join(" "), level_of(&words[at..].join(" "))?))
    })
}

fn split_level(agent: &str, model: &Model) -> (String, String, Option<&'static str>) {
    let from_name = if model.name == model.id {
        let split = model.id.rsplit_once('-');
        split.and_then(|(stem, level)| Some((stem.to_owned(), level_of(level)?)))
    } else if agent == "agy" {
        let inner = model.name.strip_suffix(')');
        inner
            .and_then(|name| name.rsplit_once('('))
            .and_then(|(stem, level)| Some((stem.trim().to_owned(), level_of(level)?)))
    } else {
        split_words(&model.name)
    };
    let Some((name, level)) = from_name else {
        return (model.id.clone(), model.name.clone(), None);
    };
    let endings = [
        format!("-{level}"),
        "-extra-high".to_owned(),
        "-x-high".to_owned(),
    ];
    let id = endings
        .iter()
        .find_map(|ending| model.id.strip_suffix(ending.as_str()))
        .unwrap_or(&model.id);
    (id.to_owned(), name, Some(level))
}

pub(super) fn choices(agent: &str, offered: &Offered) -> Vec<Choice> {
    let mut found: Vec<Choice> = Vec::new();
    for model in &offered.models {
        let joined = matches!(agent, "agy" | "devin");
        if agent == "devin" && model.id.split('-').any(|part| DEVIN_EXTRAS.contains(&part)) {
            continue;
        }
        let (id, name, level) = if joined {
            split_level(agent, model)
        } else {
            (model.id.clone(), model.name.clone(), None)
        };
        let variant = Variant {
            id: model.id.clone(),
            level,
            cost: model.cost.clone(),
        };
        let known = found
            .iter_mut()
            .find(|choice| joined && same_name(&choice.name, &name));
        match known {
            Some(choice) => choice.variants.push(variant),
            None => found.push(Choice {
                id,
                name,
                efforts: model.efforts.clone(),
                variants: vec![variant],
            }),
        }
    }
    for choice in &mut found {
        if matches!(agent, "agy" | "devin") {
            let mut levels: Vec<_> = choice.variants.iter().filter_map(|of| of.level).collect();
            levels.sort_by_key(|level| level_rank(level));
            levels.dedup();
            choice.efforts = Some(levels.into_iter().map(str::to_owned).collect());
        }
    }
    found
}

impl Choice {
    pub fn is_free(&self, level: Option<&str>) -> bool {
        let mut of = self
            .variants
            .iter()
            .filter(|variant| level.is_none() || variant.level == level)
            .peekable();
        of.peek().is_some() && of.all(|variant| is_free(variant.cost.as_deref()))
    }

    pub fn view(&self) -> Value {
        let mut row = json!({"id": self.id, "name": self.name});
        if let Some(efforts) = &self.efforts {
            row["efforts"] = json!(efforts);
        }
        let mut costs: Vec<&str> = Vec::new();
        for cost in self.variants.iter().filter_map(|of| of.cost.as_deref()) {
            if !costs.contains(&cost) {
                costs.push(cost);
            }
        }
        if !costs.is_empty() {
            row["cost"] = json!(costs.join(" / "));
            row["paid"] = json!(!self.is_free(None));
        }
        row
    }
}

/// Also finds the names an older app still sends, which contain the level.
pub(super) fn find_choice<'a>(
    choices: &'a [Choice],
    id: &str,
) -> Option<(&'a Choice, Option<&'static str>)> {
    if let Some(choice) = choices.iter().find(|choice| choice.id == id) {
        return Some((choice, None));
    }
    choices.iter().find_map(|choice| {
        let variant = choice.variants.iter().find(|variant| variant.id == id)?;
        Some((choice, variant.level))
    })
}

/// The levels to show while the model is unknown: those that every model has.
pub(super) fn common_efforts(choices: &[Choice]) -> Option<Vec<String>> {
    let mut lists = choices
        .iter()
        .filter_map(|choice| choice.efforts.as_ref())
        .filter(|levels| !levels.is_empty());
    let mut common = lists.next()?.clone();
    for levels in lists {
        common.retain(|level| levels.contains(level));
    }
    Some(common)
}

type Setting = (String, Option<String>);

/// Such as `GPT-6-Luna xhigh`.
fn setting_in(text: &str, choices: &[Choice]) -> Option<Setting> {
    let named = |text: &str| {
        let mut choices = choices.iter();
        choices.find(|choice| same_name(text, &choice.name) || same_name(text, &choice.id))
    };
    if let Some(choice) = named(text) {
        return Some((choice.id.clone(), None));
    }
    let (name, level) = split_words(text)?;
    Some((named(&name)?.id.clone(), Some(level.to_owned())))
}

/// What the Agent shows below its input. That is newer than its history, which
/// learns of a change only with the next turn.
pub(super) fn shown_setting(agent: &str, lines: &[String], choices: &[Choice]) -> Option<Setting> {
    if !matches!(agent, "agy" | "codex" | "devin") {
        return None;
    }
    let input = lines
        .iter()
        .rposition(|line| line.trim_start().starts_with(['›', '>', '❭', '❯']))?;
    lines[input + 1..].iter().find_map(|line| {
        let parts: Vec<&str> = line.split('·').map(str::trim).collect();
        parts.iter().enumerate().find_map(|(at, part)| {
            let (model, level) = setting_in(part.strip_suffix(" fast").unwrap_or(part), choices)?;
            if agent != "agy" {
                return Some((model, level));
            }
            let level = parts.get(at + 1).and_then(|part| level_of(part));
            Some((model, level.map(str::to_owned)))
        })
    })
}

/// Codex writes `Model changed to gpt-6-luna xhigh` when it took a choice.
pub(super) fn announced_setting(lines: &[String], choices: &[Choice]) -> Option<Setting> {
    let said = lines
        .iter()
        .rev()
        .find_map(|line| line.trim().strip_prefix("• Model changed to "))?;
    let said = said.split(" for this ").next().unwrap_or(said);
    setting_in(said.trim(), choices)
}

#[cfg(test)]
#[path = "terminal_model_choices_tests.rs"]
mod terminal_model_choices_tests;
