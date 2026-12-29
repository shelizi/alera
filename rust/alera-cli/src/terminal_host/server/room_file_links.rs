//! File names in the words of a message that lead to a file. The place an Agent
//! works in comes first. What only lies elsewhere is offered as a choice, since
//! the same name can mean another file there.
use super::room_mentioned_files::{bare, candidates, is_place_elsewhere, MAX_TEXT, SENTENCE_ENDS};
use super::work_places::{names_folder, spelled, worktree_of, Worktree};
use super::worktree_file_names::{FileNames, MAX_SAME};
use super::ServerCommand;
use alera_core::runtime::RoomMessage;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tokio::sync::mpsc::UnboundedSender;

const MAX_NAMES: usize = 60;
/// Files that people name without an extension.
const PLAIN: [&str; 4] = ["Makefile", "makefile", "Dockerfile", "LICENSE"];

/// A file some words may mean, whether or not it is still there.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Meant {
    #[serde(skip)]
    pub(super) path: PathBuf,
    /// Below the worktree, or the whole path outside of all.
    pub(super) shown: String,
    pub(super) project: Option<String>,
    pub(super) worktree: Option<String>,
    pub(super) project_id: Option<String>,
    pub(super) workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct FileLink {
    /// As it stands in the message, with the line.
    pub(super) text: String,
    pub(super) line: Option<u32>,
    /// Found where the Agent works, so a single file needs no choice.
    pub(super) near: bool,
    pub(super) files: Vec<Meant>,
}

#[derive(Debug, PartialEq)]
struct Named {
    text: String,
    /// With `/`.
    name: String,
    line: Option<u32>,
    whole: bool,
}

fn named(candidate: &str) -> Option<Named> {
    let text = candidate.trim_end_matches(SENTENCE_ENDS);
    let (name, line) = match text.rsplit_once("#L") {
        Some((name, line)) if line.starts_with(|c: char| c.is_ascii_digit()) => (name, line),
        _ => {
            let name = bare(text);
            (name, text[name.len()..].trim_start_matches(':'))
        }
    };
    let digits = line
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(line.len());
    let line = line[..digits].parse().ok().filter(|line| *line > 0);
    if name.len() < 3 || name.len() > 1024 || is_place_elsewhere(name) {
        return None;
    }
    let path = Path::new(name);
    let file = path.file_name()?.to_str()?;
    let kind = file
        .rsplit_once('.')
        .filter(|(before, _)| !before.is_empty() || name.contains('/'));
    // `0.91.68` is no file, and neither is the end of a sentence.
    let kind = kind.is_some_and(|(_, kind)| {
        (1..=10).contains(&kind.len())
            && kind.bytes().all(|b| b.is_ascii_alphanumeric())
            && kind.bytes().any(|b| b.is_ascii_alphabetic())
    });
    let whole = path.is_absolute();
    let within = path
        .components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !kind && !PLAIN.contains(&file) || !whole && !within {
        return None;
    }
    let name = name.replace('\\', "/");
    let name = name.trim_start_matches("./").to_owned();
    Some(Named {
        text: text.to_owned(),
        name,
        line,
        whole,
    })
}

/// What could be the name of a file, each once.
fn names_in(text: &str) -> Vec<Named> {
    let mut end = text.len().min(MAX_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // Words of other scripts often touch a name without a space.
    let apart =
        |c: char| !c.is_ascii() || c.is_ascii_whitespace() || "`\"'<>|*?(),;=[]{}!".contains(c);
    let plain = text[..end].split(apart).map(str::to_owned);
    let mut seen = HashSet::new();
    let all = candidates(text).into_iter().chain(plain);
    let all: Vec<Named> = all
        .filter_map(|word| named(&word))
        .filter(|name| seen.insert(name.text.clone()))
        .take(MAX_NAMES)
        .collect();
    // The same name without the line that always follows it leads nowhere else.
    let times = |name: &Named| text.matches(&name.text).count();
    let always = |name: &Named| {
        all.iter().any(|other| {
            other.name == name.name
                && other.text.len() > name.text.len()
                && times(other) == times(name)
        })
    };
    let kept: Vec<bool> = all.iter().map(|name| !always(name)).collect();
    all.into_iter()
        .zip(kept)
        .filter_map(|(name, keep)| keep.then_some(name))
        .collect()
}

/// What tells where the Agent of a message works.
#[derive(Clone, Copy, Default)]
pub(super) struct Work<'a> {
    pub(super) workspace: Option<&'a str>,
    pub(super) project: Option<&'a str>,
    /// Where its tools were seen.
    pub(super) seen: Option<&'a str>,
}

/// The most likely place first.
fn near<'a>(text: &str, work: Work<'_>, all: &'a [Worktree]) -> Vec<&'a Worktree> {
    let text = spelled(text);
    let mut near: Vec<&Worktree> = Vec::new();
    let add = |near: &mut Vec<&'a Worktree>, tree: &'a Worktree| {
        if !near.iter().any(|known| known.spelled == tree.spelled) {
            near.push(tree);
        }
    };
    let own_project = |tree: &&Worktree| {
        work.project
            .is_none_or(|project| project == tree.project_id)
    };
    // The report often says it itself. The folder of a worktree may begin with
    // that of the main one, so the longest counts.
    let mut said: Vec<&Worktree> = all
        .iter()
        .filter(|tree| !tree.main && own_project(tree) && names_folder(&text, &tree.spelled))
        .collect();
    said.sort_by_key(|tree| std::cmp::Reverse(tree.spelled.len()));
    said.into_iter().for_each(|tree| add(&mut near, tree));
    if let Some(seen) = work.seen.map(spelled) {
        all.iter()
            .filter(|tree| tree.spelled == seen)
            .for_each(|tree| add(&mut near, tree));
    }
    all.iter()
        .filter(|tree| {
            tree.workspace_id
                .as_deref()
                .is_some_and(|id| Some(id) == work.workspace)
        })
        .for_each(|tree| add(&mut near, tree));
    if near.is_empty() {
        all.iter()
            .filter(|tree| tree.main && Some(tree.project_id.as_str()) == work.project)
            .for_each(|tree| add(&mut near, tree));
    }
    near
}

fn meant(tree: &Worktree, below: &str) -> Meant {
    Meant {
        path: tree.path.join(below),
        shown: below.to_owned(),
        project: Some(tree.project.clone()).filter(|name| !name.is_empty()),
        worktree: Some(tree.name.clone()),
        project_id: Some(tree.project_id.clone()),
        workspace_id: tree.workspace_id.clone(),
    }
}

fn whole(name: &str, all: &[Worktree]) -> Meant {
    let path = PathBuf::from(name);
    match worktree_of(&path, all) {
        Some(tree) => Meant {
            path,
            ..meant(tree, name.get(tree.spelled.len() + 1..).unwrap_or(name))
        },
        None => Meant {
            path,
            shown: name.to_owned(),
            project: None,
            worktree: None,
            project_id: None,
            workspace_id: None,
        },
    }
}

/// The links of one message, as far as they are known by now.
pub(super) fn links_in(
    message: &RoomMessage,
    work: Work<'_>,
    all: &[Worktree],
    files: &FileNames,
    inbox: &UnboundedSender<ServerCommand>,
) -> Vec<FileLink> {
    let names = names_in(&message.text);
    if names.is_empty() {
        return Vec::new();
    }
    let near = near(&message.text, work, all);
    let sought: Vec<&str> = names
        .iter()
        .filter(|name| !name.whole)
        .map(|name| name.name.as_str())
        .collect();
    let mut answers: HashMap<&Path, _> = HashMap::new();
    if !sought.is_empty() {
        for tree in &near {
            answers.insert(
                tree.path.as_path(),
                files.known(&tree.path, true, &sought, inbox),
            );
        }
    }
    let mut links = Vec::new();
    let mut missing: Vec<&Named> = Vec::new();
    for name in &names {
        let link = |near: bool, files: Vec<Meant>| FileLink {
            text: name.text.clone(),
            line: name.line,
            near,
            files,
        };
        if name.whole {
            links.push(link(true, vec![whole(&name.name, all)]));
            continue;
        }
        // A better place that did not answer yet must not be passed over.
        let mut known = true;
        let mut found = None;
        for tree in &near {
            match answers[tree.path.as_path()].get(&name.name) {
                None => {
                    known = false;
                    break;
                }
                Some(places) if !places.is_empty() => {
                    found = Some(places.iter().map(|below| meant(tree, below)).collect());
                    break;
                }
                Some(_) => {}
            }
        }
        match found {
            Some(files) => links.push(link(true, files)),
            None if known => missing.push(name),
            None => {}
        }
    }
    if missing.is_empty() {
        return links;
    }
    let sought: Vec<&str> = missing.iter().map(|name| name.name.as_str()).collect();
    let mut elsewhere: Vec<&Worktree> = all
        .iter()
        .filter(|tree| !answers.contains_key(tree.path.as_path()))
        .collect();
    // Worktrees of one project mostly hold the same files: one is enough.
    elsewhere.sort_by_key(|tree| {
        (
            Some(tree.project_id.as_str()) != work.project,
            !tree.main,
            tree.workspace_id.is_none(),
        )
    });
    let mut found: HashMap<&str, Vec<Meant>> = HashMap::new();
    let mut seen = HashSet::new();
    for tree in elsewhere {
        for (name, places) in files.known(&tree.path, false, &sought, inbox) {
            let Some(name) = sought.iter().find(|sought| **sought == name) else {
                continue;
            };
            for below in places {
                if seen.insert((*name, tree.project_id.as_str(), below.clone())) {
                    found.entry(name).or_default().push(meant(tree, &below));
                }
            }
        }
    }
    links.extend(missing.into_iter().filter_map(|name| {
        let mut files = found.get(name.name.as_str())?.clone();
        files.truncate(MAX_SAME + 1);
        Some(FileLink {
            text: name.text.clone(),
            line: name.line,
            near: false,
            files,
        })
    }));
    links
}

#[cfg(test)]
#[path = "room_file_links_tests.rs"]
mod tests;
