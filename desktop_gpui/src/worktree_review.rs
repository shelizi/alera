//! What someone wants to look at in a worktree from the chat, what the Host
//! says about it, and how a place is written.
use serde_json::{json, Value};

/// The parts of a place, from the widest to the narrowest. The Host comes
/// first once chats reach worktrees of other computers.
pub fn place_text(host: Option<&str>, project: &str, worktree: &str, branch: Option<&str>) -> String {
    let parts = [host.unwrap_or_default(), project, worktree, branch.unwrap_or_default()];
    let parts = parts.into_iter().map(str::trim).filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(" › ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReviewView {
    Changes,
    Graph,
}

/// A worktree that a message leads to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ReviewTarget {
    pub project_id: String,
    pub workspace_id: String,
    pub instance_id: String,
    pub workspace_name: String,
    /// The work whose own changes can be shown.
    pub assignment_id: Option<String>,
    /// The report whose changes are meant, instead of the newest.
    pub message_id: Option<String>,
}

fn known(value: &Value, key: &str) -> Option<String> {
    let text = value[key].as_str().filter(|text| !text.is_empty());
    text.map(str::to_owned)
}

impl ReviewTarget {
    /// What a Bot shows in a message.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            project_id: known(value, "projectId").unwrap_or_default(),
            workspace_id: known(value, "workspaceId")?,
            instance_id: known(value, "workspaceInstanceId").unwrap_or_default(),
            workspace_name: known(value, "workspaceName").unwrap_or_default(),
            assignment_id: None,
            message_id: None,
        })
    }

    pub fn request(&self) -> Value {
        let mut request = json!({"workspaceId":self.workspace_id});
        if !self.instance_id.is_empty() {
            request["workspaceInstanceId"] = json!(self.instance_id);
        }
        if let Some(id) = &self.assignment_id {
            request["assignmentId"] = json!(id);
        }
        if let Some(id) = &self.message_id {
            request["messageId"] = json!(id);
        }
        request
    }

    /// Whether both open the same tab, whatever the worktree is called now.
    pub fn same(&self, other: &Self) -> bool {
        self.request() == other.request()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewState {
    Ready,
    /// It was removed, or another worktree took its place.
    Gone,
    NoGit,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReviewScope {
    /// From where the branch began to its last commit.
    #[default]
    Branch,
    Work,
    Uncommitted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFile {
    pub path: String,
    /// Missing when the report keeps it.
    pub diff: Option<String>,
    pub truncated: bool,
}

/// What a piece of work changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkChanges {
    pub files: Vec<WorkFile>,
    /// How many files are not listed.
    pub more: u64,
    /// Another Agent worked in the same worktree.
    pub shared: bool,
    pub message_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorktreeReview {
    pub state: ReviewState,
    pub project: String,
    pub worktree: String,
    pub branch: Option<String>,
    /// Missing before the first commit.
    pub head: Option<String>,
    /// The worktree is on the base branch itself.
    pub on_base: bool,
    /// The name of the base, and the commit where the branch began.
    pub base: Option<(String, String)>,
    pub work: Option<WorkChanges>,
}

/// A text of the shared catalog, a placeholder in it, and what stands there.
pub type ReviewNote = (&'static str, &'static str, String);

impl WorktreeReview {
    pub fn read(value: &Value) -> Self {
        let work = &value["work"];
        Self {
            state: match value["state"].as_str() {
                Some("ready") => ReviewState::Ready,
                Some("gone") => ReviewState::Gone,
                Some("noGit") => ReviewState::NoGit,
                _ => ReviewState::Failed,
            },
            project: known(value, "projectName").unwrap_or_default(),
            worktree: known(value, "workspaceName").unwrap_or_default(),
            branch: known(value, "branch"),
            head: known(value, "head"),
            on_base: value["onBase"] == true,
            base: known(&value["base"], "name").zip(known(&value["base"], "mergeBase")),
            // Work without changes has nothing to choose.
            work: work["files"].get(0).is_some().then(|| WorkChanges {
                files: work["files"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|file| {
                        Some(WorkFile {
                            path: known(file, "path")?,
                            diff: file["diff"].as_str().map(str::to_owned),
                            truncated: file["truncated"] == true,
                        })
                    })
                    .collect(),
                more: work["more"].as_u64().unwrap_or(0),
                shared: work["shared"] == true,
                message_id: known(work, "messageId"),
            }),
        }
    }

    /// The scopes there are, in the order of the choice.
    pub fn scopes(&self) -> Vec<ReviewScope> {
        let work = self.work.is_some().then_some(ReviewScope::Work);
        let first = Some(ReviewScope::Branch);
        [first, work, Some(ReviewScope::Uncommitted)].into_iter().flatten().collect()
    }

    /// Why there is nothing to show, with the name that belongs in it. None
    /// when Git has to be asked.
    pub fn note(&self, view: ReviewView, scope: ReviewScope) -> Option<ReviewNote> {
        let plain = |text| Some((text, "", String::new()));
        match self.state {
            ReviewState::Gone => {
                return plain("This worktree was removed, so there is nothing to show.");
            }
            ReviewState::NoGit => {
                return plain("This folder is not in Git, so there are no changes to compare.");
            }
            ReviewState::Failed => return plain("The worktree could not be read."),
            ReviewState::Ready => {}
        }
        let Some(head) = &self.head else {
            return plain("This repository has no commits yet.");
        };
        match (view, scope) {
            (ReviewView::Changes, ReviewScope::Branch) => {}
            _ => return None,
        }
        if self.on_base {
            return Some((
                "This worktree is on the base branch {branch} itself. Look at Uncommitted instead.",
                "branch",
                self.branch.clone().unwrap_or_default(),
            ));
        }
        match &self.base {
            None => plain("No base branch to compare with was found."),
            Some((base, began)) if began == head => Some((
                "This branch has no commits that {base} does not have.",
                "base",
                base.clone(),
            )),
            Some(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Value {
        json!({"state":"ready","projectId":"p","projectName":"Alera","workspaceId":"w",
            "workspaceInstanceId":"i","workspaceName":"feature","branch":"feat/a","head":"b",
            "onBase":false,"base":{"name":"main","mergeBase":"a"},"work":null})
    }

    #[test]
    fn a_place_leaves_out_what_is_not_known() {
        assert_eq!(place_text(None, "Alera", "feature", Some("feat/a")), "Alera › feature › feat/a");
        assert_eq!(place_text(Some("NAS"), "Alera", " ", None), "NAS › Alera");
        assert_eq!(place_text(None, "", "", None), "");
    }

    #[test]
    fn a_target_asks_only_for_what_it_knows() {
        let shown = json!({"projectId":"p","workspaceId":"w","workspaceInstanceId":"i","workspaceName":"n"});
        let mut target = ReviewTarget::read(&shown).unwrap();
        assert_eq!(target.request(), json!({"workspaceId":"w","workspaceInstanceId":"i"}));
        let renamed = ReviewTarget { workspace_name: "other".into(), ..target.clone() };
        assert!(target.same(&renamed));
        target.assignment_id = Some("a".into());
        target.message_id = Some("m".into());
        assert!(!target.same(&renamed));
        assert_eq!(target.request()["messageId"], "m");
        assert!(ReviewTarget::read(&json!({"projectId":"p"})).is_none());
        assert!(ReviewTarget::read(&Value::Null).is_none());
    }

    #[test]
    fn a_review_says_why_there_is_nothing_to_compare() {
        use {ReviewScope::*, ReviewView::*};
        let note = |change: &dyn Fn(&mut Value), view, scope| {
            let mut value = ready();
            change(&mut value);
            WorktreeReview::read(&value).note(view, scope)
        };
        assert_eq!(note(&|_| {}, Changes, Branch), None);
        for state in ["gone", "noGit", "failed", "new state"] {
            assert!(note(&|value| value["state"] = json!(state), Graph, Uncommitted).is_some());
        }
        let on_base = |value: &mut Value| value["onBase"] = json!(true);
        assert_eq!(note(&on_base, Changes, Branch).unwrap().2, "feat/a");
        assert_eq!(note(&on_base, Changes, Uncommitted), None);
        assert_eq!(note(&on_base, Graph, Branch), None);
        let same = |value: &mut Value| value["head"] = json!("a");
        assert_eq!(note(&same, Changes, Branch).unwrap().2, "main");
        assert!(note(&|value| value["base"] = Value::Null, Changes, Branch).is_some());
        assert!(note(&|value| value["head"] = Value::Null, Graph, Branch).is_some());
    }

    #[test]
    fn the_work_is_offered_only_when_it_is_known() {
        use ReviewScope::*;
        let mut value = ready();
        assert_eq!(WorktreeReview::read(&value).scopes(), [Branch, Uncommitted]);
        value["work"] = json!({"files":[{"path":"a.txt","added":1,"removed":0,"diff":"+a"},
            {"path":"b.txt","truncated":true},{"added":1}],"more":2,"shared":true,"messageId":"m"});
        let review = WorktreeReview::read(&value);
        assert_eq!(review.scopes(), [Branch, Work, Uncommitted]);
        assert_eq!(review.note(ReviewView::Changes, Work), None);
        let work = review.work.unwrap();
        assert_eq!((work.files.len(), work.more, work.shared), (2, 2, true));
        assert_eq!(work.files[0].diff.as_deref(), Some("+a"));
        assert!(work.files[1].diff.is_none() && work.files[1].truncated);
        value["work"] = json!({"files":[]});
        assert_eq!(WorktreeReview::read(&value).work, None);
    }
}
