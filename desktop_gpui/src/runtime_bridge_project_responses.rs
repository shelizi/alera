//! Typed project settings and Git favorites readbacks from the existing Runtime Host.

use serde_json::Value;
use std::io::{self, ErrorKind};

/// Origin of the *effective* Runtime Host project configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostProjectConfigOrigin {
    UiOverride,
    RepoFile,
    None,
}

impl HostProjectConfigOrigin {
    pub fn label(self) -> &'static str {
        match self {
            Self::UiOverride => "UI override",
            Self::RepoFile => "Repository alera.toml",
            Self::None => "Defaults (no repo file)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct HostProjectSettingsDocument {
    pub config: Value,
    pub origin: HostProjectConfigOrigin,
    pub repo_config_error: bool,
}

pub(super) fn parse_host_project_settings_document(
    response: &Value,
    project_id: &str,
) -> io::Result<HostProjectSettingsDocument> {
    if response.get("kind").and_then(Value::as_str) != Some("projectConfig")
        || response.get("projectId").and_then(Value::as_str) != Some(project_id)
    {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Effective project config response mismatched",
        ));
    }
    let origin = match response.get("origin").and_then(Value::as_str) {
        Some("uiOverride") => HostProjectConfigOrigin::UiOverride,
        Some("repoFile") => HostProjectConfigOrigin::RepoFile,
        Some("none") => HostProjectConfigOrigin::None,
        _ => {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Unknown effective ProjectConfig source",
            ))
        }
    };
    let repo_config_error = match response.get("error") {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.is_empty(),
        _ => {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "Invalid ProjectConfig error field",
            ))
        }
    };
    if repo_config_error && origin != HostProjectConfigOrigin::RepoFile {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Unexpected ProjectConfig source error",
        ));
    }
    let config = response
        .get("config")
        .filter(|config| config.is_object())
        .cloned()
        .ok_or_else(|| {
            io::Error::new(ErrorKind::InvalidData, "Effective project config missing")
        })?;
    Ok(HostProjectSettingsDocument {
        config,
        origin,
        repo_config_error,
    })
}

/// Canonical root-scope response from the shared Runtime Host. A list from
/// a nested scope or malformed legacy transport must never enable writes.
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct WorkspaceGitFavorites {
    pub scope_key:String,
    pub relative_root:Option<String>,
    pub branches:Vec<String>,
}

fn valid_favorite_relative_root(path:&str)->bool{
    !path.is_empty() && path.len()<=1024 && !path.contains(['\\',':','\0']) && path.split('/').all(|part|!part.is_empty() && part!="." && part!=".." && !part.chars().any(char::is_control))
}

pub fn parse_workspace_git_favorites(response:&Value)->io::Result<WorkspaceGitFavorites>{
    let value=parse_git_favorites_reply(response)?;
    if value.relative_root.is_some(){return Err(io::Error::new(ErrorKind::InvalidData,"Expected root Git favorites"));}
    Ok(value)
}

pub(super) fn parse_scoped_git_favorites(response:&Value,directory:&str)->io::Result<WorkspaceGitFavorites>{
    let value=parse_git_favorites_reply(response)?;
    if !valid_favorite_relative_root(directory) || value.relative_root.as_ref().is_some_and(|relative|
        relative!=directory && !directory.strip_prefix(relative).is_some_and(|suffix|suffix.starts_with('/'))){
        return Err(io::Error::new(ErrorKind::InvalidData,"Host favorite repository does not contain the requested directory"));
    }
    Ok(value)
}

pub(super) fn parse_git_favorites_reply(response:&Value)->io::Result<WorkspaceGitFavorites>{
    let invalid=||io::Error::new(ErrorKind::InvalidData,"Invalid Git favorites scope or branches");
    let scope=response["scopeKey"].as_str().ok_or_else(invalid)?;
    let (project,relative):(String,Option<String>)=serde_json::from_str(scope).map_err(|_|invalid())?;
    if project.is_empty() || project.len()>256 || project.chars().any(char::is_control)
        || relative.as_deref().is_some_and(|root|!valid_favorite_relative_root(root))
        || serde_json::to_string(&(project.as_str(),&relative))?!=scope {return Err(invalid());}
    let branches:Vec<String>=serde_json::from_value(response["branches"].clone()).map_err(|_|invalid())?;
    let mut seen=std::collections::HashSet::new();
    if branches.len()>80 || branches.iter().any(|branch|branch.is_empty() || branch.len()>256
        || branch.starts_with('-') || branch.chars().any(char::is_control) || !seen.insert(branch.as_str())){
        return Err(invalid());
    }
    Ok(WorkspaceGitFavorites{scope_key:scope.to_owned(),relative_root:relative,branches})
}
