//! Where the files lie that messages speak of. The workspace of a card only
//! says where the Terminal was opened, so the Host also watches which worktree
//! the tools of an Agent really touch.
use super::room_requests::stored;
use super::worktree_file_names::FileNames;
use super::{ServerActor, ServerCommand};
use crate::agent_status::{hook_tool, AgentHookEvent};
use crate::terminal_host::host_error::HostResult;
use alera_core::runtime::{ProjectKind, RuntimeStore, WorkspaceKind};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc::UnboundedSender;

const MAX_WATCHED: usize = 512;
const MAX_WORDS: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub(super) struct Worktree {
    pub(super) path: PathBuf,
    /// The same path as [spelled] writes it.
    pub(super) spelled: String,
    pub(super) name: String,
    pub(super) branch: Option<String>,
    pub(super) project_id: String,
    pub(super) project: String,
    /// None for one that Alera does not know, which a phone never gets.
    pub(super) workspace_id: Option<String>,
    pub(super) main: bool,
}

/// One spelling for paths that come from Agents, commands and Git.
pub(super) fn spelled(text: &str) -> String {
    let mut plain = text.replace('\\', "/");
    if cfg!(windows) {
        while let Some(at) = plain.find("//") {
            plain.replace_range(at..at + 1, "");
        }
        plain.make_ascii_lowercase();
    }
    plain
}

/// Whether `text` names the folder or something in it. Git Bash writes
/// `/c/work` for `c:/work`.
pub(super) fn names_folder(text: &str, folder: &str) -> bool {
    let whole = |folder: &str| {
        text.match_indices(folder).any(|(at, _)| {
            let next = text[at + folder.len()..].chars().next();
            next.is_none_or(|next| !next.is_alphanumeric() && !matches!(next, '-' | '_' | '.'))
        })
    };
    let shell = folder
        .split_once(":/")
        .filter(|(drive, _)| cfg!(windows) && drive.len() == 1);
    folder.len() > 3
        && (whole(folder) || shell.is_some_and(|(drive, rest)| whole(&format!("/{drive}/{rest}"))))
}

/// All worktrees Alera knows, and those Git knows of the same projects.
pub(super) async fn all_worktrees(
    store: &RuntimeStore,
    names: &FileNames,
    inbox: &UnboundedSender<ServerCommand>,
) -> HostResult<Vec<Worktree>> {
    let projects = store.list_projects().await.map_err(stored)?;
    let in_git: HashSet<&str> = projects
        .iter()
        .filter(|project| project.kind == ProjectKind::GitRepository)
        .map(|project| project.id.as_str())
        .collect();
    let titles: HashMap<&str, &str> = projects
        .iter()
        .map(|project| (project.id.as_str(), project.name.as_str()))
        .collect();
    let mut all: Vec<Worktree> = Vec::new();
    for item in store.list_all_workspaces().await.map_err(stored)? {
        all.push(Worktree {
            spelled: spelled(&item.path),
            path: item.path.into(),
            name: item.name,
            branch: item.branch,
            project: (*titles.get(item.project_id.as_str()).unwrap_or(&"")).to_owned(),
            project_id: item.project_id,
            workspace_id: Some(item.id),
            main: item.kind == WorkspaceKind::Main,
        });
    }
    let mut seen: HashSet<String> = all.iter().map(|tree| tree.spelled.clone()).collect();
    let main: Vec<Worktree> = all
        .iter()
        .filter(|tree| tree.main && in_git.contains(tree.project_id.as_str()))
        .cloned()
        .collect();
    for main in main {
        for path in names.linked(&main.path, inbox) {
            let spelled = spelled(&path.to_string_lossy());
            if !seen.insert(spelled.clone()) {
                continue;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            all.push(Worktree {
                path,
                spelled,
                name,
                branch: None,
                workspace_id: None,
                main: false,
                ..main.clone()
            });
        }
    }
    Ok(all)
}

/// The worktree `path` lies in, which may itself lie in another one.
pub(super) fn worktree_of<'a>(path: &Path, all: &'a [Worktree]) -> Option<&'a Worktree> {
    let path = spelled(&path.to_string_lossy());
    all.iter()
        .filter(|tree| {
            path.strip_prefix(&tree.spelled)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|tree| tree.spelled.len())
}

#[derive(Default)]
struct Watched {
    /// Each touch weighs less the longer it is ago.
    touched: HashMap<PathBuf, f32>,
    saved: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct WorkPlaces(HashMap<String, Watched>);

fn words(value: &Value, into: &mut String) {
    match value {
        Value::String(text) if into.len() + text.len() <= MAX_WORDS => {
            into.push_str(text);
            into.push('\n');
        }
        Value::Array(items) => items.iter().for_each(|item| words(item, into)),
        Value::Object(items) => items.values().for_each(|item| words(item, into)),
        _ => {}
    }
}

/// Which worktrees a tool touches, and how much that says.
fn touches<'a>(event: &AgentHookEvent, all: &'a [Worktree]) -> (Vec<&'a Worktree>, f32) {
    let Some((tool, input)) = hook_tool(&event.payload) else {
        return (Vec::new(), 0.0);
    };
    let file = [
        "file_path",
        "filePath",
        "path",
        "notebook_path",
        "TargetFile",
    ]
    .iter()
    .find_map(|key| input[key].as_str());
    let text = match file {
        Some(file) => file.to_owned(),
        None => {
            let mut text = String::new();
            words(input, &mut text);
            text
        }
    };
    let text = spelled(&text);
    let named: Vec<&Worktree> = all
        .iter()
        .filter(|tree| names_folder(&text, &tree.spelled))
        .collect();
    let inner = |tree: &&Worktree| {
        !named.iter().any(|other| {
            other
                .spelled
                .strip_prefix(&tree.spelled)
                .is_some_and(|rest| rest.starts_with('/'))
        })
    };
    let mut named: Vec<&Worktree> = named.iter().copied().filter(|tree| inner(tree)).collect();
    if named.is_empty() {
        // A command says nothing more than where it ran.
        let ran = event.payload["cwd"]
            .as_str()
            .map(|cwd| format!("{}/", spelled(cwd)));
        named.extend(ran.and_then(|ran| worktree_of(Path::new(&ran), all)));
        return (named, 0.5);
    }
    let tool = tool.to_ascii_lowercase();
    let changes = ["edit", "write", "patch", "replace", "create"]
        .iter()
        .any(|word| tool.contains(word));
    (named, if changes { 3.0 } else { 1.0 })
}

impl WorkPlaces {
    /// The place to save, when another one is the most likely now.
    fn touched(&mut self, assignment: &str, at: &[&Worktree], weight: f32) -> Option<PathBuf> {
        if self.0.len() > MAX_WATCHED {
            self.0.clear();
        }
        let watched = self.0.entry(assignment.to_owned()).or_default();
        watched
            .touched
            .values_mut()
            .for_each(|value| *value *= 0.95);
        for tree in at {
            *watched.touched.entry(tree.path.clone()).or_default() += weight;
        }
        let most = watched.touched.iter().max_by(|a, b| a.1.total_cmp(b.1));
        let most = most.map(|(path, _)| path.clone())?;
        (watched.saved.as_ref() != Some(&most)).then(|| {
            watched.saved = Some(most.clone());
            most
        })
    }
}

impl ServerActor {
    /// Never holds back the status of the Agent: what fails is only logged.
    pub(super) async fn follow_work_place(&mut self, event: &AgentHookEvent) {
        if hook_tool(&event.payload).is_none() {
            return;
        }
        let Some(session) = self.sessions.get(&event.terminal_session_id) else {
            return;
        };
        let instance = session.instance_id();
        let store = self.runtime_store.clone();
        let work = store
            .bot_assignment_of_session(&event.terminal_session_id, instance)
            .await;
        let Ok(Some(work)) = work else { return };
        let Ok(all) = all_worktrees(&store, &self.rooms.files.names, &self.inbox).await else {
            return;
        };
        let (at, weight) = touches(event, &all);
        if at.is_empty() {
            return;
        }
        if let Some(place) = self.rooms.work.touched(&work.id, &at, weight) {
            let saved = store
                .note_work_place(&work.id, &place.to_string_lossy())
                .await;
            if let Err(error) = saved {
                tracing::warn!("the folder of an Agent was not saved: {error:#}");
            }
        }
    }
}

#[cfg(test)]
#[path = "work_places_tests.rs"]
pub(super) mod tests;
