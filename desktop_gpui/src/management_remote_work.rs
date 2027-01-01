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
    /// What the work was started with. None for what is set on that computer.
    pub model: Option<String>,
    pub effort: Option<String>,
    /// Why nobody can say that it runs with the model.
    pub model_note: Option<String>,
    pub files: Vec<RemoteFile>,
    /// Who is in charge. None for work that takes no further orders, and from
    /// an older Host.
    pub owner: Option<PeerOwner>,
    /// Someone on the other computer is in charge.
    pub taken_over: bool,
    pub accepted_by: Option<PeerOwner>,
    pub can_accept: bool,
    pub can_take_back: bool,
}

/// Who is in charge of work one computer does for another. "Remote" is the
/// computer that gave the work out, "host" the one that does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeerOwner {
    RemoteLead,
    RemoteUser,
    HostUser,
    HostLead,
}

impl PeerOwner {
    pub fn read(value: &Value) -> Option<Self> {
        Some(match value.as_str()? {
            "remoteLead" => Self::RemoteLead,
            "remoteUser" => Self::RemoteUser,
            "hostUser" => Self::HostUser,
            "hostLead" => Self::HostLead,
            _ => return None,
        })
    }
}

/// Who is in charge of work another computer asked this one for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeerControl {
    pub owner: PeerOwner,
    pub accepted_by: Option<PeerOwner>,
    pub can_take_over: bool,
    pub can_hand_back: bool,
}

impl PeerControl {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            owner: PeerOwner::read(&value["owner"])?,
            accepted_by: PeerOwner::read(&value["acceptedBy"]),
            can_take_over: value["canTakeOver"] == true,
            can_hand_back: value["canHandBack"] == true,
        })
    }
}

/// A file the other computer is receiving for this work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RemoteFile {
    pub file_id: String,
    pub name: String,
    pub size: u64,
    pub sent_bytes: u64,
    pub state: String,
    pub problem: Option<String>,
    /// The message it goes with. Empty from an older Host.
    pub message_id: String,
}

impl RemoteFile {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            file_id: text(value, "fileId")?,
            name: text(value, "name")?,
            size: value["size"].as_u64().unwrap_or(0),
            sent_bytes: value["sentBytes"]
                .as_u64()
                .or_else(|| value["receivedBytes"].as_u64())
                .unwrap_or(0),
            state: text(value, "state").unwrap_or_else(|| "pending".into()),
            problem: text(value, "problem"),
            message_id: text(value, "messageId").unwrap_or_default(),
        })
    }

    /// Whether the file was given out with this work, not with a later message.
    pub fn of_work(&self, assignment: &str) -> bool {
        self.message_id.is_empty() || self.message_id == assignment
    }

    pub fn done(&self) -> bool {
        matches!(self.state.as_str(), "sent" | "ready")
    }

    pub fn active(&self) -> bool {
        matches!(self.state.as_str(), "pending" | "sending" | "receiving")
    }

    pub fn progress_percent(&self) -> u64 {
        if self.size == 0 {
            return 0;
        }
        ((u128::from(self.sent_bytes.min(self.size)) * 100) / u128::from(self.size)) as u64
    }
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
            model: text(value, "model"),
            effort: text(value, "effort"),
            model_note: text(value, "modelNote"),
            owner: PeerOwner::read(&value["owner"]),
            taken_over: value["takenOver"] == true,
            accepted_by: PeerOwner::read(&value["acceptedBy"]),
            can_accept: value["canAccept"] == true,
            can_take_back: value["canTakeBack"] == true,
            files: value["files"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(RemoteFile::read)
                .collect(),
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
    pub supports_attachments: bool,
    /// Whether a model and a thinking level can be chosen for work there.
    pub supports_model_choice: bool,
    pub projects: Vec<RemoteProject>,
    /// The computer allows more projects than its list carries.
    pub more_projects: bool,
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
            supports_attachments: value["supportsAttachments"] == true,
            supports_model_choice: value["supportsModelChoice"] == true,
            more_projects: value["moreProjects"] == true,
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

pub const UNSUPPORTED_REMOTE_FILES: &str =
    "The other computer does not support receiving files yet. Update Alera there.";

/// Whether an attachment makes the selected remote computer unavailable.
pub fn remote_attachment_problem(
    supports_attachments: bool,
    has_attachments: bool,
) -> Option<&'static str> {
    (has_attachments && !supports_attachments).then_some(UNSUPPORTED_REMOTE_FILES)
}

const FILE_PROBLEM_TEMPLATES: [&str; 10] = [
    "{name} is larger than 25 MB and cannot be sent.",
    "{name} is empty and cannot be sent.",
    "{name} looks like a secret file and was not sent.",
    "{name} no longer exists.",
    "{name} changed while it was being sent. Send it again.",
    "The other computer does not have enough storage space for {name}.",
    "{name} could not be verified after transfer.",
    "{name} is not a regular file that can be sent.",
    "{name} could not be read.",
    "{name} could not be sent.",
];

/// The shared English key reported by Host and the filename it names.
pub fn remote_file_problem(text: &str) -> Option<(&'static str, String)> {
    FILE_PROBLEM_TEMPLATES.iter().find_map(|template| {
        let (before, after) = template.split_once("{name}")?;
        let name = text.strip_prefix(before)?.strip_suffix(after)?;
        let plain = !name.is_empty()
            && !name.contains(['/', '\\', ':'])
            && !name.contains(char::is_control);
        plain.then(|| (*template, name.to_owned()))
    })
}

/// What a Host says about a model or a thinking level it does not take. A
/// longer sentence comes before one that would take it in.
const MODEL_PROBLEM_TEMPLATES: [&str; 9] = [
    "The computer that does the work could not check whether its Agent has the model {model}. Look at its Terminal.",
    "{agent} does not offer the model {model}. It offers: {models}.",
    "{agent} does not offer the model {model}.",
    "The model {model} has no thinking levels to choose from.",
    "The model {model} does not take the thinking level {effort}. It takes: {efforts}.",
    "{agent} does not know this thinking level. It takes: {efforts}.",
    "{agent} cannot be started with a chosen model.",
    "{agent} cannot be started with a chosen thinking level.",
    "This is not the name of a model of {agent}.",
];

/// The template that [text] was made from, and what was put into it. The names
/// of models may hold a slash.
pub fn remote_model_problem(text: &str) -> Option<(&'static str, Vec<(&'static str, String)>)> {
    MODEL_PROBLEM_TEMPLATES.iter().find_map(|template| {
        let mut parts = template.split('{');
        let mut rest = text.strip_prefix(parts.next()?)?;
        let mut said = Vec::new();
        let mut parts = parts.peekable();
        while let Some(part) = parts.next() {
            let (name, after) = part.split_once('}')?;
            // What follows the last name ends the sentence.
            let end = match parts.peek() {
                None => rest.strip_suffix(after)?.len(),
                Some(_) => rest.find(after)?,
            };
            if end == 0 {
                return None;
            }
            said.push((name, rest[..end].to_owned()));
            rest = &rest[end + after.len()..];
        }
        Some((*template, said))
    })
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
    fn a_sentence_about_a_model_is_matched_with_all_its_names() {
        let (template, said) =
            remote_model_problem("Codex does not offer the model a/b-1.2. It offers: x, y.")
                .unwrap();
        assert!(template.ends_with("It offers: {models}."));
        let said: Vec<_> = said.iter().map(|(name, value)| (*name, &**value)).collect();
        assert_eq!(
            said,
            [("agent", "Codex"), ("model", "a/b-1.2"), ("models", "x, y")]
        );
        let (short, _) = remote_model_problem("Codex does not offer the model gpt-5.5.").unwrap();
        assert_eq!(short, "{agent} does not offer the model {model}.");
        assert_eq!(remote_model_problem("The transfer failed."), None);
    }

    #[test]
    fn who_is_in_charge_is_read_and_an_older_host_says_nothing() {
        let work = RemoteWork::read(&json!({"runtimeId":"r","hostName":"Studio",
            "owner":"hostUser","takenOver":true,"canAccept":true,"canTakeBack":true}))
        .unwrap();
        assert_eq!(work.owner, Some(PeerOwner::HostUser));
        assert!(work.taken_over && work.can_accept && work.can_take_back);
        let older = RemoteWork::read(&json!({"runtimeId":"r","hostName":"Studio"})).unwrap();
        assert!(older.owner.is_none() && !older.taken_over);
        assert!(!older.can_accept && !older.can_take_back);
        let control = PeerControl::read(&json!({"owner":"remoteLead","canTakeOver":true})).unwrap();
        assert!(control.can_take_over && !control.can_hand_back);
        assert!(PeerControl::read(&json!(null)).is_none());
    }

    #[test]
    fn files_of_a_later_message_do_not_count_for_the_work() {
        let work = RemoteWork::read(&json!({"runtimeId":"r","hostName":"Studio","files":[
            {"messageId":"job","fileId":"a","name":"a.png"},
            {"messageId":"more","fileId":"b","name":"b.png"},
            {"fileId":"c","name":"c.png"}]}))
        .unwrap();
        let own = work.files.iter().filter(|file| file.of_work("job"));
        assert!(own.map(|file| file.file_id.as_str()).eq(["a", "c"]));
        assert_eq!(work.files[1].message_id, "more");
    }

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
            "supportsAttachments":true,
            "projects":[{"id":"app","name":"Website","worktrees":[{"id":"main","name":"main"}]}],
            "profiles":[{"id":"codex","name":"Codex","agentType":"codex"}]
        }))
        .unwrap();
        assert_eq!(host.state, "ready");
        assert!(host.supports_attachments);
        let older_host = RemoteHost::read(&json!({
            "runtimeId":"older","name":"Older","state":"ready"
        }))
        .unwrap();
        assert!(!older_host.supports_attachments);
        assert_eq!(host.project("app").unwrap().worktrees[0].id, "main");
        assert_eq!(host.profiles[0].agent_type, "codex");
        assert!(RemoteWork::read(&json!({"runtimeId":"studio"})).is_none());
        let older = RemoteWork::read(&json!({"runtimeId":"studio","hostName":"Studio"})).unwrap();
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

    #[test]
    fn remote_work_reads_attachment_progress_and_file_problems() {
        let work = RemoteWork::read(&json!({
            "runtimeId":"studio","hostName":"Studio",
            "files":[
                {"fileId":"one","name":"notes.txt","size":100,"sentBytes":55,"state":"sending"},
                {"fileId":"two","name":"large.zip","size":200,"sentBytes":0,"state":"failed",
                    "problem":"large.zip is larger than 25 MB and cannot be sent."}
            ]
        }))
        .unwrap();
        assert_eq!(work.files.len(), 2);
        assert!(work.files[0].active());
        assert_eq!(work.files[0].progress_percent(), 55);
        assert_eq!(
            work.files[1].problem.as_deref(),
            Some("large.zip is larger than 25 MB and cannot be sent.")
        );
        assert!(!work.files[1].active() && !work.files[1].done());
    }

    #[test]
    fn remote_attachment_problems_preserve_the_shared_english_wording() {
        assert_eq!(
            remote_attachment_problem(false, true),
            Some("The other computer does not support receiving files yet. Update Alera there.")
        );
        assert_eq!(remote_attachment_problem(false, false), None);
        assert_eq!(remote_attachment_problem(true, true), None);
        assert_eq!(
            remote_file_problem("notes.txt is larger than 25 MB and cannot be sent."),
            Some((
                "{name} is larger than 25 MB and cannot be sent.",
                "notes.txt".into()
            ))
        );
        assert_eq!(
            remote_file_problem(
                "The other computer does not have enough storage space for data.zip."
            ),
            Some((
                "The other computer does not have enough storage space for {name}.",
                "data.zip".into()
            ))
        );
        assert_eq!(
            remote_file_problem(
                "The other computer does not have enough storage space for database_dump.sql."
            ),
            Some((
                "The other computer does not have enough storage space for {name}.",
                "database_dump.sql".into()
            ))
        );
        for leaked in [
            "Subdir/secret.txt could not be read.",
            "C:\\work\\notes.txt could not be read.",
            "notes:bad.txt could not be read.",
            "notes\nbad.txt could not be read.",
        ] {
            assert_eq!(remote_file_problem(leaked), None, "{leaked}");
        }
        assert_eq!(remote_file_problem("The transfer failed."), None);
    }
}
