//! Data the group chat shows about work on another Alera computer.
use serde_json::Value;

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// A paired computer the current Host may ask to start work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemotePeer {
    pub runtime_id: String,
    pub name: String,
}

/// A project from another computer that already has group chat work.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteRoom {
    /// `peer:<runtimeId>:<projectId>`, unique across computers.
    pub project_id: String,
    pub runtime_id: String,
    pub host_name: String,
    pub name: String,
}

/// Work that belongs to another computer, as the current Host last heard it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RemoteWork {
    pub runtime_id: String,
    pub host_name: String,
    pub project_name: String,
    pub title: String,
    pub contact: Option<String>,
    pub arrived: bool,
    pub checking: bool,
    pub can_check: bool,
    pub stopping: bool,
    pub stop_problem: Option<String>,
}

impl RemoteWork {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            runtime_id: text(value, "runtimeId")?,
            host_name: text(value, "hostName")?,
            project_name: text(value, "projectName").unwrap_or_default(),
            title: text(value, "title").unwrap_or_default(),
            contact: text(value, "contact"),
            arrived: value["arrived"] != false,
            checking: value["checking"] == true,
            can_check: value["canCheck"] == true,
            stopping: value["stopping"] == true,
            stop_problem: text(value, "stopProblem"),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteWorktree {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteProfile {
    pub id: String,
    pub name: String,
    pub agent_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteProject {
    pub id: String,
    pub name: String,
    pub worktrees: Vec<RemoteWorktree>,
}

impl RemoteProject {
    pub fn room_id(&self, runtime_id: &str) -> String {
        format!("peer:{runtime_id}:{}", self.id)
    }
}

/// The most recent catalog and connection state reported for another computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteHost {
    pub runtime_id: String,
    pub name: String,
    /// `ready`, `looking`, `unknown`, or an unavailable state from the Host.
    pub state: String,
    pub problem: Option<String>,
    pub projects: Vec<RemoteProject>,
    pub profiles: Vec<RemoteProfile>,
}

impl RemoteHost {
    pub fn read(value: &Value) -> Option<Self> {
        let project = |item: &Value| {
            Some(RemoteProject {
                id: text(item, "id")?,
                name: text(item, "name").unwrap_or_default(),
                worktrees: item["worktrees"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tree| {
                        Some(RemoteWorktree {
                            id: text(tree, "id")?,
                            name: text(tree, "name").unwrap_or_default(),
                        })
                    })
                    .collect(),
            })
        };
        let profile = |item: &Value| {
            Some(RemoteProfile {
                id: text(item, "id")?,
                name: text(item, "name").unwrap_or_default(),
                agent_type: text(item, "agentType").unwrap_or_default(),
            })
        };
        Some(Self {
            runtime_id: text(value, "runtimeId")?,
            name: text(value, "name").unwrap_or_default(),
            state: text(value, "state").unwrap_or_else(|| "unknown".into()),
            problem: text(value, "problem"),
            projects: value["projects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(project)
                .collect(),
            profiles: value["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(profile)
                .collect(),
        })
    }

    pub fn project(&self, id: &str) -> Option<&RemoteProject> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub fn room(&self, project: &RemoteProject) -> String {
        project.room_id(&self.runtime_id)
    }
}

/// A remote Host, project, worktree and Agent selected for dispatch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteRoomStart {
    pub runtime_id: String,
    pub project_id: String,
    pub workspace_id: String,
    pub profile_id: String,
}

/// Matches `#host project`, `#host/`, or a word from either name.
pub fn remote_project_matches(query: &str, host: &str, project: &str) -> bool {
    let query = query.trim().to_lowercase();
    let (host, project) = (host.to_lowercase(), project.to_lowercase());
    if let Some((host_query, project_query)) = query.split_once('/') {
        let (host_query, project_query) = (host_query.trim(), project_query.trim());
        return !host_query.is_empty()
            && host.contains(host_query)
            && (project_query.is_empty() || project.contains(project_query));
    }
    if host.contains(&query) || project.contains(&query) {
        return true;
    }
    query.char_indices().any(|(index, ch)| {
        if !ch.is_whitespace() {
            return false;
        }
        let host_query = query[..index].trim();
        let project_query = query[index + ch.len_utf8()..].trim();
        !host_query.is_empty()
            && !project_query.is_empty()
            && host.contains(host_query)
            && project.contains(project_query)
    })
}

/// Finds a remote project room identifier without confusing same-named projects.
pub fn split_remote_room_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix("peer:")?;
    let (runtime_id, project_id) = rest.split_once(':')?;
    (!runtime_id.is_empty() && !project_id.is_empty()).then_some((runtime_id, project_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remote_room_ids_keep_projects_separate_between_computers() {
        let project = RemoteProject {
            id: "app".into(),
            ..Default::default()
        };
        assert_eq!(project.room_id("studio"), "peer:studio:app");
        assert_eq!(project.room_id("laptop"), "peer:laptop:app");
        assert_eq!(
            split_remote_room_id("peer:studio:app"),
            Some(("studio", "app"))
        );
        assert_eq!(split_remote_room_id("peer:studio:"), None);
        assert_eq!(split_remote_room_id("local:app"), None);
    }

    #[test]
    fn remote_project_search_matches_host_then_project_and_host_prefixes() {
        assert!(remote_project_matches("studio web", "Studio", "Website"));
        assert!(remote_project_matches("studio/", "Studio", "Website"));
        assert!(remote_project_matches("studio/web", "Studio", "Website"));
        assert!(remote_project_matches("site", "Studio", "Website"));
        assert!(!remote_project_matches(
            "studio mobile",
            "Studio",
            "Website"
        ));
        assert!(!remote_project_matches("/", "Studio", "Website"));
    }

    #[test]
    fn remote_host_reads_catalog_and_remote_status_without_guessing() {
        let host = RemoteHost::read(&json!({
            "runtimeId":"studio",
            "name":"Studio",
            "state":"ready",
            "projects":[{"id":"app","name":"Website","worktrees":[{"id":"main","name":"main"}]}],
            "profiles":[{"id":"codex","name":"Codex","agentType":"codex"}]
        }))
        .unwrap();
        assert_eq!(host.state, "ready");
        assert_eq!(host.project("app").unwrap().worktrees[0].id, "main");
        assert_eq!(host.profiles[0].agent_type, "codex");
        assert!(RemoteWork::read(&json!({"runtimeId":"studio"})).is_none());
        let older = RemoteWork::read(&json!({"runtimeId":"studio","hostName":"Studio"}))
            .unwrap();
        assert!(older.arrived && !older.checking && !older.can_check);
        let work = RemoteWork::read(&json!({
            "runtimeId":"studio","hostName":"Studio","contact":"offline",
            "arrived":false,"checking":true,"canCheck":true,
            "stopping":true,"stopProblem":"Not stopped"
        }))
        .unwrap();
        assert_eq!(work.contact.as_deref(), Some("offline"));
        assert!(!work.arrived && work.checking && work.can_check);
        assert!(work.stopping);
    }
}
