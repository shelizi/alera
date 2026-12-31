//! What the Host has saved about the terminals in the Resource Manager: which
//! ones belong to a tab, and the names a person knows them by. The sidebar
//! catalog cannot answer this, because it leaves out folders that are missing
//! or that Git does not list, and it can be older than a new worktree.
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};

/// Characters of an ID that tell two rows without a name apart.
const SHORT_ID_CHARS: usize = 6;

#[derive(Debug, Default)]
pub struct ResourceInventory {
    /// Sessions a saved terminal tab claims. Closing depends on it, so an
    /// incomplete answer of the Host is an error and never a smaller set.
    pub terminal_session_ids: HashSet<String>,
    pub names: ResourceNames,
}

/// For display only. Nothing here may decide whether a terminal is closed.
#[derive(Debug, Default)]
pub struct ResourceNames {
    projects: HashMap<String, String>,
    /// Name and project of each workspace.
    workspaces: HashMap<String, (String, String)>,
    /// Titles of the saved tabs by session.
    titles: HashMap<String, String>,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
}

impl ResourceInventory {
    /// Reads all Host-persisted terminal tabs, including those opened by
    /// another desktop window, Classic, or an Agent's workspace.
    pub fn read(mut request: impl FnMut(&str, Value) -> io::Result<Value>) -> io::Result<Self> {
        let mut inventory = Self::default();
        let names = &mut inventory.names;
        let workspaces = request("workspace.listAll", json!({}))?;
        let workspaces = workspaces
            .as_array()
            .ok_or_else(|| invalid("Host omitted workspace inventory"))?;
        let mut workspace_ids = HashSet::new();
        for workspace in workspaces {
            let workspace_id = workspace["id"]
                .as_str()
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| invalid("Host workspace inventory was invalid"))?;
            if !workspace_ids.insert(workspace_id) {
                return Err(invalid("Host workspace inventory contained duplicate IDs"));
            }
            if let (Some(name), Some(project)) =
                (text(&workspace["name"]), text(&workspace["projectId"]))
            {
                names.workspaces.insert(
                    workspace_id.to_owned(),
                    (name.to_owned(), project.to_owned()),
                );
            }
            let tabs = request("tab.list", json!({"workspaceId": workspace_id}))?;
            let tabs = tabs
                .as_array()
                .ok_or_else(|| invalid("Host omitted workspace tab inventory"))?;
            for tab in tabs {
                let kind = tab["kind"]
                    .as_str()
                    .ok_or_else(|| invalid("Host tab inventory was invalid"))?;
                if kind != "terminal" {
                    continue;
                }
                if tab["workspaceId"].as_str() != Some(workspace_id) {
                    return Err(invalid("Host tab inventory crossed workspace scope"));
                }
                let tab_id = tab["id"]
                    .as_str()
                    .filter(|id| !id.trim().is_empty())
                    .ok_or_else(|| invalid("Host terminal tab ID was invalid"))?;
                let payload = tab["payload"]
                    .as_object()
                    .ok_or_else(|| invalid("Host terminal tab payload was invalid"))?;
                let session_id = match payload.get("terminalSessionId") {
                    None | Some(Value::Null) => tab_id,
                    Some(Value::String(id)) if !id.trim().is_empty() => id.as_str(),
                    Some(Value::String(_)) => tab_id,
                    Some(_) => return Err(invalid("Host terminal tab session ID was invalid")),
                };
                if let Some(title) = text(&tab["title"]) {
                    names.titles.insert(session_id.to_owned(), title.to_owned());
                }
                inventory.terminal_session_ids.insert(session_id.to_owned());
            }
        }
        // Only names come from here, so a failure must not hide the tabs.
        if let Ok(projects) = request("project.list", json!({})) {
            for project in projects.as_array().into_iter().flatten() {
                if let (Some(id), Some(name)) = (text(&project["id"]), text(&project["name"])) {
                    names.projects.insert(id.to_owned(), name.to_owned());
                }
            }
        }
        Ok(inventory)
    }
}

impl ResourceNames {
    pub fn project(&self, id: &str) -> Option<&str> {
        self.projects.get(id).map(String::as_str)
    }

    pub fn workspace(&self, id: &str) -> Option<&str> {
        self.workspaces.get(id).map(|(name, _)| name.as_str())
    }

    pub fn project_of(&self, workspace: &str) -> Option<&str> {
        self.workspaces
            .get(workspace)
            .map(|(_, project)| project.as_str())
    }

    /// The title of the tab with the Agent beside it, as Classic shows them. A
    /// terminal whose tab is not known yet goes by its Agent, never by its ID.
    pub fn terminal(
        &self,
        session: &str,
        agent: Option<&str>,
        terminal: &str,
    ) -> (String, Option<String>) {
        match self.titles.get(session) {
            Some(title) => (
                title.clone(),
                agent.filter(|agent| agent != title).map(str::to_owned),
            ),
            None => (agent.unwrap_or(terminal).to_owned(), None),
        }
    }
}

/// Tells terminals without a tab apart: where each one runs, if that is still
/// known, and the start of its ID.
pub fn orphan_detail(workspace: Option<&str>, session: &str) -> String {
    let id: String = session.chars().take(SHORT_ID_CHARS).collect();
    match workspace {
        Some(workspace) => format!("{workspace} · {id}"),
        None => id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(method: &str, payload: Value) -> io::Result<Value> {
        Ok(match (method, payload["workspaceId"].as_str()) {
            ("workspace.listAll", _) => json!([
                {"id":"w1","projectId":"p1","name":"feat/names"},
                {"id":"w2","projectId":"p2","name":"main","archivedAt":"2026-12-31T00:00:00Z"},
            ]),
            ("project.list", _) => json!([{"id":"p1","name":"alera"},{"id":"p2","name":"vpn"}]),
            ("tab.list", Some("w1")) => json!([
                {"id":"t1","workspaceId":"w1","kind":"terminal","title":" Fix the names ",
                 "payload":{"terminalSessionId":"s1","manualTitle":true}},
                {"id":"t2","workspaceId":"w1","kind":"terminal","title":" ","payload":{}},
                {"id":"t3","workspaceId":"w1","kind":"editor","title":"main.rs","payload":{}},
            ]),
            ("tab.list", Some("w2")) => json!([]),
            _ => return Err(ErrorKind::NotFound.into()),
        })
    }

    #[test]
    fn names_come_from_the_saved_tabs_workspaces_and_projects() {
        let inventory = ResourceInventory::read(host).unwrap();
        assert_eq!(
            inventory.terminal_session_ids,
            HashSet::from(["s1".to_owned(), "t2".to_owned()])
        );
        let names = &inventory.names;
        assert_eq!(names.project_of("w1"), Some("p1"));
        assert_eq!(names.project("p1"), Some("alera"));
        assert_eq!(names.workspace("w2"), Some("main"));
        assert_eq!(
            names.terminal("s1", Some("Claude"), "Terminal"),
            ("Fix the names".to_owned(), Some("Claude".to_owned()))
        );
        assert_eq!(
            names.terminal("s1", None, "Terminal"),
            ("Fix the names".to_owned(), None)
        );
    }

    #[test]
    fn a_terminal_without_a_title_never_shows_its_id() {
        let names = ResourceInventory::read(host).unwrap().names;
        assert_eq!(
            names.terminal("t2", Some("Codex"), "Terminal"),
            ("Codex".to_owned(), None)
        );
        assert_eq!(
            names.terminal("gone", None, "Terminal"),
            ("Terminal".to_owned(), None)
        );
    }

    #[test]
    fn missing_project_names_do_not_hide_the_tabs() {
        let inventory = ResourceInventory::read(|method, payload| {
            if method == "project.list" {
                return Err(ErrorKind::TimedOut.into());
            }
            host(method, payload)
        })
        .unwrap();
        assert!(inventory.terminal_session_ids.contains("s1"));
        assert_eq!(inventory.names.project("p1"), None);
        assert_eq!(inventory.names.project_of("w1"), Some("p1"));
    }

    #[test]
    fn an_incomplete_answer_is_no_inventory() {
        let failing = ResourceInventory::read(|method, payload| {
            if payload["workspaceId"] == "w2" {
                return Err(ErrorKind::TimedOut.into());
            }
            host(method, payload)
        });
        assert!(failing.is_err());
        let moved = ResourceInventory::read(|method, payload| {
            if payload["workspaceId"] == "w2" {
                return Ok(json!([{"id":"t9","workspaceId":"w1","kind":"terminal","payload":{}}]));
            }
            host(method, payload)
        });
        assert!(moved.is_err());
        let bad_session = ResourceInventory::read(|method, payload| {
            if payload["workspaceId"] == "w2" {
                return Ok(json!([{"id":"t9","workspaceId":"w2","kind":"terminal",
                    "payload":{"terminalSessionId":7}}]));
            }
            host(method, payload)
        });
        assert!(bad_session.is_err());
    }

    #[test]
    fn orphans_are_told_apart_by_their_place_and_a_short_id() {
        assert_eq!(orphan_detail(Some("main"), "0123456789"), "main · 012345");
        assert_eq!(orphan_detail(None, "0123456789"), "012345");
    }
}
