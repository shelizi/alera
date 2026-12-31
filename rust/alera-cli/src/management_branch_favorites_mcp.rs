//! The tool that shows and changes the favorite branches of a project, the
//! same ones the Git Graph and the branch lists of the apps mark with a star.
use serde_json::{json, Map, Value};

pub(crate) const TOOL: &str = "alera.branch_favorites";
pub(crate) const NAMES: &[&str] = &["action", "projectId", "workspaceId", "branches"];
const MAX_AT_ONCE: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FavoriteAction {
    List,
    Add,
    Remove,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FavoriteScope {
    Project(String),
    Workspace(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BranchFavorites {
    pub action: FavoriteAction,
    pub scope: FavoriteScope,
    pub branches: Vec<String>,
}

pub(crate) fn definition() -> Value {
    let id = || json!({"type":"string","minLength":1,"maxLength":256});
    json!({"name":TOOL,
        "description":"Show or change the favorite branches of a project, which the user sees with a star in the Git Graph and the branch lists of every app. Add or remove only what the user asks for. Give exactly one of projectId and workspaceId, with exact values of alera.list_projects or alera.list_workspaces; all worktrees of a project share its favorites. branches is needed for add and remove. A branch to add must exist: a local one by its name, one of a remote like origin/topic. Nothing changes when one of them is unknown, and the answer names similar ones. Every answer lists all favorites after the change; alreadyFavorites and notFavorites are no errors, and missing names favorites whose branch is gone. This changes no Git branch.",
        "inputSchema":{"type":"object","properties":{
            "action":{"type":"string","enum":["list","add","remove"]},
            "projectId":id(),
            "workspaceId":id(),
            "branches":{"type":"array","minItems":1,"maxItems":MAX_AT_ONCE,"uniqueItems":true,"items":id()}},
            "required":["action"],"additionalProperties":false},
        "annotations":{"readOnlyHint":false,"destructiveHint":false}})
}

impl BranchFavorites {
    /// The names of the arguments were checked before.
    pub(crate) fn parse(args: &Map<String, Value>) -> Result<Self, &'static str> {
        let exact = |value: &Value| {
            value
                .as_str()
                .filter(|text| {
                    !text.trim().is_empty()
                        && text.len() <= 256
                        && !text.chars().any(char::is_control)
                })
                .map(str::to_owned)
        };
        let action = match args.get("action").and_then(Value::as_str) {
            Some("list") => FavoriteAction::List,
            Some("add") => FavoriteAction::Add,
            Some("remove") => FavoriteAction::Remove,
            _ => return Err("Expected the action list, add or remove"),
        };
        let scope = match (args.get("projectId"), args.get("workspaceId")) {
            (Some(id), None) => exact(id).map(FavoriteScope::Project),
            (None, Some(id)) => exact(id).map(FavoriteScope::Workspace),
            _ => None,
        }
        .ok_or("Give exactly one of projectId and workspaceId")?;
        let mut branches = Vec::new();
        match (action, args.get("branches")) {
            (FavoriteAction::List, None) => {}
            (FavoriteAction::List, Some(_)) => return Err("list takes no branches"),
            (_, given) => {
                let given = given
                    .and_then(Value::as_array)
                    .filter(|all| (1..=MAX_AT_ONCE).contains(&all.len()))
                    .ok_or("Expected 1-20 branch names")?;
                for branch in given {
                    let branch = exact(branch).ok_or("Expected 1-20 branch names")?;
                    if !branches.contains(&branch) {
                        branches.push(branch);
                    }
                }
            }
        }
        Ok(Self {
            action,
            scope,
            branches,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::management_mcp::ExtraRequest;

    #[test]
    fn it_takes_one_place_and_the_branches_the_action_needs() {
        let ok = |args: Value| ExtraRequest::parse(TOOL, &args).is_ok();
        assert!(ok(json!({"action":"list","projectId":"p"})));
        assert!(ok(
            json!({"action":"add","projectId":"p","branches":["main"]})
        ));
        assert!(ok(
            json!({"action":"remove","workspaceId":"w","branches":["main","origin/topic"]})
        ));
        assert!(!ok(json!({"projectId":"p"})));
        assert!(!ok(json!({"action":"list"})));
        assert!(!ok(
            json!({"action":"list","projectId":"p","workspaceId":"w"})
        ));
        assert!(!ok(
            json!({"action":"list","projectId":"p","branches":["main"]})
        ));
        assert!(!ok(json!({"action":"add","projectId":"p"})));
        assert!(!ok(json!({"action":"add","projectId":"p","branches":[]})));
        assert!(!ok(
            json!({"action":"add","projectId":"p","branches":["a\nb"]})
        ));
        assert!(!ok(
            json!({"action":"add","projectId":"p","path":"C:/","branches":["main"]})
        ));
    }
}
