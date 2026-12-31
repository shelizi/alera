//! Versioned JSON persistence for the GPUI two-pane workbench layout.
//!
//! The runtime pane projection lives in `workbench_panes`; this module owns
//! the on-disk V1 snapshot of editor pane membership and inert Host pane
//! hints. Host hints are strictly session/workspace/tab identity triples
//! and can only position an already authenticated, existing Host preview;
//! this module never opens files, attaches or starts any Host PTY. Editor keys
//! are opaque caller-defined strings — typically a stable encoding of an
//! editor tab instance — and this store treats them as inert data: it
//! never resolves them to paths, opens files, or interprets them.
//!
//! Host hints are not launch requests: the UI must match the complete triple
//! to an existing live Host session and existing preview before applying a
//! pane move. A saved hint by itself cannot resurrect, attach or duplicate
//! a Runtime Host PTY.
//!
//! Records are normalized on both read and write: empty keys are dropped,
//! duplicates keep their first occurrence (the primary pane wins a key
//! listed in both panes), and active-editor or secondary-focus references
//! that no longer point into a pane's editor list are cleared. Unknown
//! `version` values and malformed JSON are rejected; a missing file loads
//! as `None`.

use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The only layout schema version this store reads or writes.
pub const WORKBENCH_LAYOUT_VERSION: u32 = 1;

fn is_false(value: &bool) -> bool {
    !*value
}

fn primary_preview_key_is_safe(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 4096
        && !value.chars().any(char::is_control)
        && Path::new(value).components().all(|part| matches!(part, std::path::Component::Normal(_)))
}

const MAX_LAYOUT_BYTES: u64 = 64 * 1024;
const MAX_SAVED_HOST_PANE_TABS: usize = crate::terminal::MAX_OPEN_TABS;
const MAX_SAVED_HOST_ID_BYTES: usize = 256;

/// Reserved opaque Editor key for a locally recovered, unsaved scratch draft.
/// No path or raw buffer contents enter the pane-layout JSON.
pub const SCRATCH_EDITOR_KEY_PREFIX: &str = "@alera-scratch:";

pub fn scratch_layout_key(id: &str) -> Option<String> {
    if !valid_scratch_layout_identity(id) {
        return None;
    }
    Some(format!("{SCRATCH_EDITOR_KEY_PREFIX}{id}"))
}

pub fn scratch_identity_from_layout_key(key: &str) -> Option<&str> {
    key.strip_prefix(SCRATCH_EDITOR_KEY_PREFIX)
        .filter(|id| valid_scratch_layout_identity(id))
}

fn valid_scratch_layout_identity(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_SAVED_HOST_ID_BYTES
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Editor key for an open file outside the project. Older versions look for
/// it below the project, find nothing and leave it out.
pub const OUTSIDE_EDITOR_KEY_PREFIX: &str = "@alera-outside:";

pub fn outside_layout_key(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    let key = format!("{OUTSIDE_EDITOR_KEY_PREFIX}{path}");
    outside_path_from_layout_key(&key).is_some().then_some(key)
}

pub fn outside_path_from_layout_key(key: &str) -> Option<&Path> {
    key.strip_prefix(OUTSIDE_EDITOR_KEY_PREFIX)
        .filter(|path| path.len() <= 4096 && !path.chars().any(char::is_control))
        .map(Path::new)
        .filter(|path| path.is_absolute())
}

/// Split arrangement axis recorded in [`SavedWorkbenchLayoutV1`]. This is a
/// layout preference only; it never changes tab ownership.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedWorkbenchAxis {
    #[default]
    Horizontal,
    Vertical,
}

/// Pane holding keyboard focus in [`SavedWorkbenchLayoutV1`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedWorkbenchPane {
    #[default]
    Primary,
    Secondary,
}

/// Inert Host pane-position hint. Never an authorization to open or start PTYs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorkbenchHostTab {
    pub handle: String,
    pub workspace_id: String,
    pub tab_id: String,
}

impl SavedWorkbenchHostTab {
    pub fn new(
        handle: impl Into<String>,
        workspace_id: impl Into<String>,
        tab_id: impl Into<String>,
    ) -> Self {
        Self {
            handle: handle.into(),
            workspace_id: workspace_id.into(),
            tab_id: tab_id.into(),
        }
    }

    fn valid(&self) -> bool {
        [&self.handle, &self.workspace_id, &self.tab_id]
            .into_iter()
            .all(|id| {
                !id.is_empty()
                    && id.len() <= MAX_SAVED_HOST_ID_BYTES
                    && !id.chars().any(char::is_control)
            })
    }
}

/// One open worktree diff. No path means every change of the repository, and
/// no area means a file's staged and unstaged changes together.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedGitDiffTab {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub preview: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub secondary: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub active: bool,
}

impl SavedGitDiffTab {
    fn valid(&self) -> bool {
        [&self.repository, &self.path, &self.area].into_iter().flatten()
            .all(|value| !value.is_empty() && value.len() <= 1024 && !value.chars().any(char::is_control))
    }
}

/// Most commit tabs that stay open, and that a layout restores.
pub const MAX_COMMIT_TABS: usize = 32;

/// One open commit, or one file of it. Both sides are read from Git again.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedGitCommitTab {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    pub commit: String,
    pub subject: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub preview: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub secondary: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub pinned: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub active: bool,
}

impl SavedGitCommitTab {
    fn valid(&self) -> bool {
        let plain = |value: &str| value.len() <= 1024 && !value.chars().any(char::is_control);
        self.commit.len() == 40 && self.commit.bytes().all(|byte| byte.is_ascii_hexdigit()) && plain(&self.subject)
            && [&self.repository, &self.path].into_iter().flatten().all(|value| !value.is_empty() && plain(value))
    }
}

/// Versioned on-disk snapshot of the two-pane workbench layout.
///
/// Editor references are opaque caller-supplied keys; Host references are
/// inert, bounded triples which cannot start, attach or own a Host PTY.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWorkbenchLayoutV1 {
    /// Schema version; must equal [`WORKBENCH_LAYOUT_VERSION`]. Other
    /// versions are rejected on both read and write.
    pub version: u32,
    /// Split-enabled flag, recorded verbatim. The store does not derive it
    /// from pane contents.
    pub split_enabled: bool,
    /// Split arrangement axis preference.
    pub axis: SavedWorkbenchAxis,
    /// V1-compatible visual order: the secondary pane is left/above the
    /// logical primary. Older layouts default to the historical right/below.
    #[serde(default, skip_serializing_if = "is_false")]
    pub secondary_first: bool,
    /// Pane holding keyboard focus.
    pub focused_pane: SavedWorkbenchPane,
    /// Editor keys in the primary strip, in strip order.
    pub primary_editors: Vec<String>,
    /// Editor keys in the secondary strip, in strip order.
    pub secondary_editors: Vec<String>,
    /// Active editor key of the primary pane, if any.
    pub primary_active_editor: Option<String>,
    /// Active editor key of the secondary pane, if any.
    pub secondary_active_editor: Option<String>,
    /// Optional Editor pin keys, including recovered scratch identities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_editors: Vec<String>,
    /// Editors shown as the replaceable preview of their pane.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub preview_editors: Vec<String>,
    /// Inert Host pin hints. Never authorize an attach or a new PTY, and
    /// only restore pins for currently verified live Host pane identities.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_hosts: Vec<SavedWorkbenchHostTab>,
    /// Inert Host placement hints; older V1 snapshots omit these fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub primary_hosts: Vec<SavedWorkbenchHostTab>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_hosts: Vec<SavedWorkbenchHostTab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_active_host: Option<SavedWorkbenchHostTab>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_active_host: Option<SavedWorkbenchHostTab>,
    /// Inert workspace-tab IDs; they cannot open a page on their own. The
    /// persisted Host record is revalidated before a preview is restored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub primary_web_previews: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secondary_web_previews: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_web_previews: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_active_web_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_active_web_preview: Option<String>,
    /// Display hint for a kept Primary preview with a Terminal sibling.
    /// Must match the independently restored preview; never opens a file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_kept_preview: Option<String>,
    /// Inert, workspace-local Git History tab state; not a Host or Git writer.
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_history_tab_open: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_history_tab_secondary: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_history_tab_pinned: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_history_tab_active: bool,
    /// Optional until the first save: old V1 Graph tabs reopen with Classic's
    /// all-branches default instead of silently falling back to HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_history_tab_all_branches: Option<bool>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub git_history_tab_favorites_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_history_tab_selected_ref: Option<String>,
    /// V1-compatible optional Classic Git History merged-branch projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_history_tab_merged_visibility: Option<String>,
    /// Inert exact merge-target ref (not a revspec or Git authorization).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_history_tab_merged_target_ref: Option<String>,
    /// Open worktree diffs. Paths are names to look up again, never contents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub git_diff_tabs: Vec<SavedGitDiffTab>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub git_commit_tabs: Vec<SavedGitCommitTab>,
}

impl SavedWorkbenchLayoutV1 {
    /// Apply the hint only to the exact already-restored workspace preview.
    pub fn owns_restored_primary_preview(&self, restored: Option<&str>) -> bool {
        self.split_enabled
            && self.primary_kept_preview.as_deref().is_some_and(|wanted| restored == Some(wanted))
    }

    /// Parse a V1 layout document. Malformed JSON, missing fields, invalid
    /// enum values and unknown versions are rejected; the returned record
    /// is normalized.
    pub fn from_json(text: &str) -> io::Result<Self> {
        let saved: Self = serde_json::from_str(text)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        if saved.version != WORKBENCH_LAYOUT_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported workbench layout version",
            ));
        }
        Ok(saved.normalized())
    }

    /// Serialize the normalized layout. Records stamped with an unknown
    /// version are refused so every file this store writes stays readable
    /// by [`Self::from_json`].
    pub fn to_json(&self) -> io::Result<String> {
        if self.version != WORKBENCH_LAYOUT_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unsupported workbench layout version",
            ));
        }
        serde_json::to_string(&self.normalized())
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }

    /// Load a V1 layout from `path`. A missing file yields `None`; corrupt
    /// or unknown-version content is an error, never silently ignored.
    pub fn load_from_path(path: &Path) -> io::Result<Option<Self>> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if metadata.len() > MAX_LAYOUT_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Workbench layout state file exceeds 64 KiB",
            ));
        }
        let text = fs::read_to_string(path)?;
        Self::from_json(&text).map(Some)
    }

    /// Persist the normalized layout atomically: a same-directory temporary
    /// file is fully written and synced before it replaces `path`, so a
    /// crash mid-write keeps the previous complete snapshot.
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        let json = self.to_json()?;
        write_bytes_atomic(path, json.as_bytes())
    }

    /// Canonical form of this record: deduplicated non-empty editor keys,
    /// pane-exclusive secondary keys, and active/focus references that still
    /// resolve inside their pane's editor list.
    fn normalized(&self) -> Self {
        let primary_editors = normalize_keys(&self.primary_editors);
        let mut secondary_editors = normalize_keys(&self.secondary_editors);
        secondary_editors.retain(|key| !primary_editors.contains(key));
        let mut pinned_editors = normalize_keys(&self.pinned_editors);
        pinned_editors
            .retain(|key| primary_editors.contains(key) || secondary_editors.contains(key));
        let mut preview_editors = normalize_keys(&self.preview_editors);
        preview_editors.retain(|key| !pinned_editors.contains(key)
            && (primary_editors.contains(key) || secondary_editors.contains(key)));
        let primary_hosts = normalize_hosts(&self.primary_hosts);
        let mut secondary_hosts = normalize_hosts(&self.secondary_hosts);
        secondary_hosts.retain(|host| !primary_hosts.contains(host));
        let mut pinned_hosts = normalize_hosts(&self.pinned_hosts);
        pinned_hosts.retain(|host| primary_hosts.contains(host) || secondary_hosts.contains(host));
        let primary_active_host = self
            .primary_active_host
            .clone()
            .filter(|host| primary_hosts.contains(host));
        let secondary_active_host = self
            .secondary_active_host
            .clone()
            .filter(|host| secondary_hosts.contains(host));
        let primary_web_previews = normalize_keys(&self.primary_web_previews);
        let mut secondary_web_previews = normalize_keys(&self.secondary_web_previews);
        secondary_web_previews.retain(|id| !primary_web_previews.contains(id));
        let mut pinned_web_previews = normalize_keys(&self.pinned_web_previews);
        pinned_web_previews.retain(|id| {
            primary_web_previews.contains(id) || secondary_web_previews.contains(id)
        });
        let primary_active_web_preview = self
            .primary_active_web_preview
            .clone()
            .filter(|id| primary_web_previews.contains(id));
        let secondary_active_web_preview = self
            .secondary_active_web_preview
            .clone()
            .filter(|id| secondary_web_previews.contains(id));
        let primary_active_editor = self
            .primary_active_editor
            .clone()
            .filter(|key| primary_editors.contains(key));
        let secondary_active_editor = self
            .secondary_active_editor
            .clone()
            .filter(|key| secondary_editors.contains(key));
        let git_diff_tabs: Vec<_> = self.git_diff_tabs.iter().filter(|tab| tab.valid())
            .take(crate::git_working_diff_tabs::MAX_WORKING_DIFF_TABS).cloned().collect();
        let git_commit_tabs: Vec<_> = self.git_commit_tabs.iter().filter(|tab| tab.valid())
            .take(MAX_COMMIT_TABS).cloned().collect();
        let focused_pane = match self.focused_pane {
            SavedWorkbenchPane::Secondary
                if secondary_editors.is_empty()
                    && secondary_hosts.is_empty()
                    && secondary_web_previews.is_empty()
                    && !(self.split_enabled && (git_diff_tabs.iter().any(|tab| tab.secondary)
                        || git_commit_tabs.iter().any(|tab| tab.secondary)))
                    && !(self.git_history_tab_open
                        && self.split_enabled
                        && self.git_history_tab_secondary) =>
            {
                SavedWorkbenchPane::Primary
            }
            pane => pane,
        };
        let primary_kept_preview = self.primary_kept_preview.clone().filter(|key| {
            self.split_enabled
                && primary_hosts.is_empty()
                && primary_editors.is_empty()
                && !secondary_hosts.is_empty()
                && primary_preview_key_is_safe(key)
        });
        Self {
            git_diff_tabs,
            git_commit_tabs,
            preview_editors,
            version: self.version,
            split_enabled: self.split_enabled,
            axis: self.axis,
            secondary_first: self.split_enabled && self.secondary_first,
            focused_pane,
            primary_editors,
            secondary_editors,
            primary_active_editor,
            secondary_active_editor,
            pinned_editors,
            pinned_hosts,
            primary_hosts,
            secondary_hosts,
            primary_active_host,
            secondary_active_host,
            primary_web_previews,
            secondary_web_previews,
            pinned_web_previews,
            primary_active_web_preview,
            secondary_active_web_preview,
            primary_kept_preview,
            git_history_tab_open: self.git_history_tab_open,
            git_history_tab_secondary: self.git_history_tab_open
                && self.split_enabled
                && self.git_history_tab_secondary,
            git_history_tab_pinned: self.git_history_tab_open && self.git_history_tab_pinned,
            git_history_tab_active: self.git_history_tab_open && self.git_history_tab_active,
            git_history_tab_all_branches: self.git_history_tab_open.then_some(
                self.git_history_tab_favorites_only
                    || self.git_history_tab_all_branches.unwrap_or(true),
            ),
            git_history_tab_favorites_only: self.git_history_tab_open
                && self.git_history_tab_favorites_only,
            git_history_tab_selected_ref: self.git_history_tab_selected_ref.clone().filter(
                |value| {
                    self.git_history_tab_open
                        && !value.is_empty()
                        && value.len() <= 512
                        && !value.chars().any(char::is_control)
                },
            ),
            git_history_tab_merged_visibility: self
                .git_history_tab_merged_visibility
                .clone()
                .filter(|value| {
                    self.git_history_tab_open
                        && matches!(value.as_str(), "hideMergedNames" | "hideMergedGraph")
                }),
            git_history_tab_merged_target_ref: self
                .git_history_tab_merged_target_ref
                .clone()
                .filter(|value| {
                    self.git_history_tab_open
                        && !value.is_empty()
                        && value.len() <= 512
                        && !value.chars().any(char::is_control)
                }),
        }
    }
}

fn normalize_hosts(hosts: &[SavedWorkbenchHostTab]) -> Vec<SavedWorkbenchHostTab> {
    let mut normalized = Vec::new();
    for host in hosts {
        if host.valid() && !normalized.contains(host) {
            normalized.push(host.clone());
            if normalized.len() >= MAX_SAVED_HOST_PANE_TABS {
                break;
            }
        }
    }
    normalized
}

/// Drop empty keys and duplicates, keeping first-occurrence strip order.
fn normalize_keys(keys: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::with_capacity(keys.len());
    for key in keys {
        if !key.is_empty() && !normalized.contains(key) {
            normalized.push(key.clone());
        }
    }
    normalized
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Same-directory rename preserves the previous complete snapshot if the
    // process terminates while writing the replacement.
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_extension(format!("tmp-{}-{suffix}", std::process::id()));
    let write_result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn preview_split_hint_matches_only_the_independently_restored_kept_preview() {
        use crate::{model::WorkbenchModel, session::PreviewSessionStore};
        let workspace = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let mut preview = WorkbenchModel::new(workspace.path()).unwrap();
        let path = preview.root().join("read-only.md");
        fs::write(&path, "# keep separate").unwrap();
        assert!(preview.preview_path(&path));
        let ticket = preview.transient_preview_ticket(preview.active_tab().unwrap()).unwrap();
        assert!(preview.keep_preview_open(ticket));
        let session = PreviewSessionStore::new(data.path());
        session.save(&preview).unwrap();

        let mut layout = sample();
        layout.primary_editors.clear();
        layout.primary_active_editor = None;
        layout.secondary_editors.clear();
        layout.secondary_active_editor = None;
        layout.secondary_hosts = vec![SavedWorkbenchHostTab::new("host", "workspace", "tab")];
        layout.primary_kept_preview = Some("read-only.md".into());
        let saved = SavedWorkbenchLayoutV1::from_json(&layout.to_json().unwrap()).unwrap();
        assert!(!saved.owns_restored_primary_preview(None));
        assert!(!saved.owns_restored_primary_preview(Some("different.md")));
        let mut reopened = WorkbenchModel::new(workspace.path()).unwrap();
        assert_eq!(session.restore(&mut reopened).unwrap(), 1);
        let active = reopened.active_document().unwrap();
        assert!(!active.transient);
        assert!(saved.owns_restored_primary_preview(
            active.path.strip_prefix(reopened.root()).unwrap().to_str()
        ));
        assert_eq!(saved.focused_pane, SavedWorkbenchPane::Secondary);
        assert_eq!(saved.secondary_hosts.len(), 1);
        fs::remove_file(path).unwrap();
        let mut missing = WorkbenchModel::new(workspace.path()).unwrap();
        assert_eq!(session.restore(&mut missing).unwrap(), 0);
        assert!(missing.active_document().is_none());

        layout.primary_kept_preview = Some("../outside.md".into());
        assert!(SavedWorkbenchLayoutV1::from_json(&layout.to_json().unwrap()).unwrap().primary_kept_preview.is_none());
        layout.primary_kept_preview = Some("read-only.md".into());
        layout.split_enabled = false;
        assert!(SavedWorkbenchLayoutV1::from_json(&layout.to_json().unwrap()).unwrap().primary_kept_preview.is_none());
    }

    fn sample() -> SavedWorkbenchLayoutV1 {
        SavedWorkbenchLayoutV1 {
            git_diff_tabs: Vec::new(),
            git_commit_tabs: Vec::new(),
            preview_editors: Vec::new(),
            version: WORKBENCH_LAYOUT_VERSION,
            split_enabled: true,
            axis: SavedWorkbenchAxis::Vertical,
            secondary_first: false,
            focused_pane: SavedWorkbenchPane::Secondary,
            primary_editors: vec!["editor:7:1".into(), "editor:7:2".into()],
            secondary_editors: vec!["editor:8:3".into()],
            primary_active_editor: Some("editor:7:2".into()),
            secondary_active_editor: Some("editor:8:3".into()),
            pinned_editors: Vec::new(),
            pinned_hosts: Vec::new(),
            primary_hosts: Vec::new(),
            secondary_hosts: Vec::new(),
            primary_active_host: None,
            secondary_active_host: None,
            primary_web_previews: Vec::new(),
            secondary_web_previews: Vec::new(),
            pinned_web_previews: Vec::new(),
            primary_active_web_preview: None,
            secondary_active_web_preview: None,
            primary_kept_preview: None,
            git_history_tab_open: false,
            git_history_tab_secondary: false,
            git_history_tab_pinned: false,
            git_history_tab_active: false,
            git_history_tab_all_branches: None,
            git_history_tab_favorites_only: false,
            git_history_tab_selected_ref: None,
            git_history_tab_merged_visibility: None,
            git_history_tab_merged_target_ref: None,
        }
    }

    #[test]
    fn reverse_direction_is_backward_compatible_and_roundtrips_without_reassigning_tabs() {
        let mut saved = sample();
        let old_json = serde_json::to_string(&saved).unwrap();
        assert!(!old_json.contains("secondary_first"));
        assert!(
            !SavedWorkbenchLayoutV1::from_json(&old_json)
                .unwrap()
                .secondary_first
        );
        saved.secondary_first = true;
        let new_json = serde_json::to_string(&saved).unwrap();
        assert_eq!(SavedWorkbenchLayoutV1::from_json(&new_json).unwrap(), saved);
        saved.split_enabled = false;
        assert!(
            !SavedWorkbenchLayoutV1::from_json(&serde_json::to_string(&saved).unwrap())
                .unwrap()
                .secondary_first
        );
    }

    #[test]
    fn saved_host_pane_triples_are_bounded_deduplicated_and_backward_compatible() {
        let mut state = sample();
        let a = SavedWorkbenchHostTab::new("pty-a", "ws-1", "tab-a");
        let b = SavedWorkbenchHostTab::new("pty-b", "ws-1", "tab-b");
        state.primary_hosts = vec![
            a.clone(),
            a.clone(),
            SavedWorkbenchHostTab::new("", "ws", "tab"),
        ];
        state.secondary_hosts = vec![
            b.clone(),
            a.clone(),
            SavedWorkbenchHostTab::new("x".repeat(257), "ws", "tab"),
        ];
        state.secondary_active_host = Some(b.clone());
        state.focused_pane = SavedWorkbenchPane::Secondary;
        let json = state.to_json().unwrap();
        let restored = SavedWorkbenchLayoutV1::from_json(&json).unwrap();
        assert_eq!(restored.primary_hosts, vec![a]);
        assert_eq!(restored.secondary_hosts, vec![b.clone()]);
        assert_eq!(restored.secondary_active_host, Some(b));
        let legacy = r#"{"version":1,"split_enabled":true,"axis":"horizontal","focused_pane":"primary","primary_editors":[],"secondary_editors":[],"primary_active_editor":null,"secondary_active_editor":null}"#;
        let older = SavedWorkbenchLayoutV1::from_json(legacy).unwrap();
        assert!(older.primary_hosts.is_empty());
        assert!(older.secondary_hosts.is_empty());
        assert!(older.to_json().unwrap().contains("\"version\":1"));
    }

    #[test]
    fn u04_host_pins_survive_restart_only_for_current_verified_pane_triples() {
        let mut state = sample();
        let live = SavedWorkbenchHostTab::new("pty-live", "ws-live", "tab-live");
        let other = SavedWorkbenchHostTab::new("pty-other", "ws-live", "tab-other");
        let expired = SavedWorkbenchHostTab::new("pty-old", "ws-live", "tab-old");
        state.primary_hosts.push(live.clone());
        state.secondary_hosts.push(other.clone());
        state.pinned_hosts = vec![
            live.clone(),
            live.clone(),
            other.clone(),
            expired,
            SavedWorkbenchHostTab::new("bad", "", "tab"),
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        state.save_to_path(&path).unwrap();
        let restored = SavedWorkbenchLayoutV1::load_from_path(&path)
            .unwrap()
            .unwrap();
        assert_eq!(restored.pinned_hosts, vec![live.clone(), other.clone()]);

        let mut closed = restored;
        closed.primary_hosts.clear();
        closed.save_to_path(&path).unwrap();
        let no_stale_pins = SavedWorkbenchLayoutV1::load_from_path(&path)
            .unwrap()
            .unwrap();
        assert_eq!(no_stale_pins.pinned_hosts, vec![other]);

        let old_json = sample().to_json().unwrap();
        assert!(!old_json.contains("pinned_hosts"));
        assert!(SavedWorkbenchLayoutV1::from_json(&old_json)
            .unwrap()
            .pinned_hosts
            .is_empty());
    }

    #[test]
    fn git_diff_tabs_roundtrip_and_older_layouts_have_none() {
        let mut saved = sample();
        assert!(!saved.to_json().unwrap().contains("git_diff_tabs"));
        saved.secondary_editors.clear();
        saved.secondary_active_editor = None;
        let staged = SavedGitDiffTab {
            path: Some("src/a.rs".into()), area: Some("staged".into()), secondary: true, active: true, ..Default::default()
        };
        let all = SavedGitDiffTab { repository: Some("tools/nested".into()), preview: true, ..Default::default() };
        let broken = SavedGitDiffTab { path: Some("a\nb".into()), ..Default::default() };
        saved.git_diff_tabs = vec![staged.clone(), broken, all.clone()];
        let restored = SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(restored.git_diff_tabs, [staged, all]);
        // The diff alone is reason enough to keep the second pane focused.
        assert_eq!(restored.focused_pane, SavedWorkbenchPane::Secondary);
    }

    #[test]
    fn commit_tabs_and_preview_editors_roundtrip() {
        let mut saved = sample();
        let json = saved.to_json().unwrap();
        assert!(!json.contains("git_commit_tabs") && !json.contains("preview_editors"));
        let file = SavedGitCommitTab {
            commit: "a".repeat(40), subject: "fix".into(), path: Some("src/a.rs".into()), preview: true, ..Default::default()
        };
        let broken = SavedGitCommitTab { commit: "HEAD".into(), ..Default::default() };
        saved.git_commit_tabs = vec![broken, file.clone()];
        let open = saved.primary_editors[0].clone();
        saved.preview_editors = vec![open.clone(), "closed.rs".into()];
        let restored = SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(restored.git_commit_tabs, [file]);
        assert_eq!(restored.preview_editors, [open.clone()]);
        // A pinned tab is never replaced.
        saved.pinned_editors = vec![open];
        assert!(SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap().preview_editors.is_empty());
    }

    #[test]
    fn git_history_tab_roundtrips_and_cannot_reopen_from_stale_flags() {
        let mut saved = sample();
        saved.primary_editors.clear();
        saved.secondary_editors.clear();
        saved.primary_active_editor = None;
        saved.secondary_active_editor = None;
        saved.git_history_tab_open = true;
        saved.git_history_tab_secondary = true;
        saved.git_history_tab_pinned = true;
        saved.git_history_tab_active = true;
        saved.git_history_tab_all_branches = Some(false);
        saved.git_history_tab_selected_ref = Some("refs/heads/develop".into());
        saved.git_history_tab_merged_visibility = Some("hideMergedGraph".into());
        saved.git_history_tab_merged_target_ref = Some("refs/remotes/origin/release".into());
        let json = saved.to_json().unwrap();
        let restored = SavedWorkbenchLayoutV1::from_json(&json).unwrap();
        assert_eq!(restored.focused_pane, SavedWorkbenchPane::Secondary);
        assert!(restored.git_history_tab_open);
        assert!(restored.git_history_tab_secondary);
        assert!(restored.git_history_tab_pinned);
        assert!(restored.git_history_tab_active);
        assert_eq!(restored.git_history_tab_all_branches, Some(false));
        assert_eq!(
            restored.git_history_tab_selected_ref.as_deref(),
            Some("refs/heads/develop")
        );
        assert_eq!(
            restored.git_history_tab_merged_visibility.as_deref(),
            Some("hideMergedGraph")
        );
        assert_eq!(
            restored.git_history_tab_merged_target_ref.as_deref(),
            Some("refs/remotes/origin/release")
        );

        let mut closed = restored;
        closed.git_history_tab_open = false;
        let normalized = SavedWorkbenchLayoutV1::from_json(&closed.to_json().unwrap()).unwrap();
        assert!(!normalized.git_history_tab_secondary);
        assert!(!normalized.git_history_tab_pinned);
        assert!(!normalized.git_history_tab_active);
        assert_eq!(normalized.git_history_tab_all_branches, None);
        assert_eq!(normalized.git_history_tab_selected_ref, None);
        assert_eq!(normalized.git_history_tab_merged_visibility, None);
        assert_eq!(normalized.git_history_tab_merged_target_ref, None);
        assert!(!normalized.to_json().unwrap().contains("git_history_tab"));

        let mut unsplit = saved;
        unsplit.split_enabled = false;
        let safe = SavedWorkbenchLayoutV1::from_json(&unsplit.to_json().unwrap()).unwrap();
        assert!(!safe.git_history_tab_secondary);
        assert_eq!(safe.focused_pane, SavedWorkbenchPane::Primary);

        // A layout written by the previous Graph Tab implementation has no
        // scope field; on upgrade the open view should follow Classic's all
        // branch perspective, not silently revert to the current HEAD.
        let mut older = sample();
        older.git_history_tab_open = true;
        assert_eq!(older.git_history_tab_all_branches, None);
        let migrated = SavedWorkbenchLayoutV1::from_json(&older.to_json().unwrap()).unwrap();
        assert_eq!(migrated.git_history_tab_all_branches, Some(true));

        let mut favorites = older.clone();
        favorites.git_history_tab_all_branches = Some(false);
        favorites.git_history_tab_favorites_only = true;
        let favorited = SavedWorkbenchLayoutV1::from_json(&favorites.to_json().unwrap()).unwrap();
        assert_eq!(favorited.git_history_tab_all_branches, Some(true));
        assert!(favorited.git_history_tab_favorites_only);

        let mut invalid = older;
        invalid.git_history_tab_selected_ref = Some("refs/heads/invalid\nref".into());
        let sanitized = SavedWorkbenchLayoutV1::from_json(&invalid.to_json().unwrap()).unwrap();
        assert_eq!(sanitized.git_history_tab_selected_ref, None);
        let mut merged_invalid = sample();
        merged_invalid.git_history_tab_open = true;
        merged_invalid.git_history_tab_merged_visibility = Some("malicious-mode".into());
        merged_invalid.git_history_tab_merged_target_ref =
            Some("refs/heads/a\\nb".replace("\\n", "\n"));
        let sanitized =
            SavedWorkbenchLayoutV1::from_json(&merged_invalid.to_json().unwrap()).unwrap();
        assert_eq!(sanitized.git_history_tab_merged_visibility, None);
        assert_eq!(sanitized.git_history_tab_merged_target_ref, None);
    }

    #[test]
    fn scratch_layout_key_uses_only_bounded_stable_identity_not_workspace_path() {
        let id = "a".repeat(56);
        let key = scratch_layout_key(&id).expect("valid recovered draft id");
        assert_eq!(scratch_identity_from_layout_key(&key), Some(id.as_str()));
        assert!(scratch_layout_key("../escape").is_none());
        assert!(scratch_layout_key(&"a".repeat(57)).is_none());
        assert!(scratch_identity_from_layout_key("file.txt").is_none());
        assert!(scratch_identity_from_layout_key("@alera-scratch:wrong").is_none());
        let classic_id = "36e5ae42-15da-4ba7-8f8b-2ae019b49f1a";
        let classic_key = scratch_layout_key(classic_id).unwrap();
        assert_eq!(scratch_identity_from_layout_key(&classic_key), Some(classic_id));

        let mut layout = sample();
        layout.secondary_editors = vec![key.clone()];
        layout.secondary_active_editor = Some(key.clone());
        let restored = SavedWorkbenchLayoutV1::from_json(&layout.to_json().unwrap()).unwrap();
        assert_eq!(restored.secondary_editors, vec![key.clone()]);
        assert_eq!(
            restored.secondary_active_editor.as_deref(),
            Some(key.as_str())
        );
    }

    #[test]
    fn json_roundtrip_preserves_layout_and_schema_names() {
        let saved = sample();
        let json = saved.to_json().unwrap();
        assert_eq!(
            json,
            concat!(
                "{\"version\":1,\"split_enabled\":true,\"axis\":\"vertical\",",
                "\"focused_pane\":\"secondary\",",
                "\"primary_editors\":[\"editor:7:1\",\"editor:7:2\"],",
                "\"secondary_editors\":[\"editor:8:3\"],",
                "\"primary_active_editor\":\"editor:7:2\",",
                "\"secondary_active_editor\":\"editor:8:3\"}"
            )
        );
        assert_eq!(SavedWorkbenchLayoutV1::from_json(&json).unwrap(), saved);
    }

    #[test]
    fn disk_roundtrip_saves_and_loads_the_same_layout() {
        let workspace = tempfile::tempdir().unwrap();
        let path = workspace.path().join("nested").join("layout.json");
        let saved = sample();
        saved.save_to_path(&path).unwrap();
        let loaded = SavedWorkbenchLayoutV1::load_from_path(&path)
            .unwrap()
            .unwrap();
        assert_eq!(loaded, saved);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\":1"));
        assert!(text.contains("\"primary_editors\":[\"editor:7:1\""));
    }

    #[test]
    fn old_layout_is_readable_and_pinned_keys_are_pane_scoped() {
        let old_json = sample().to_json().unwrap();
        assert!(!old_json.contains("pinned_editors"));
        assert!(SavedWorkbenchLayoutV1::from_json(&old_json)
            .unwrap()
            .pinned_editors
            .is_empty());
        let mut saved = sample();
        saved.pinned_editors = vec![
            "editor:7:2".into(),
            "editor:7:2".into(),
            "editor:8:3".into(),
            "outside-pane".into(),
            String::new(),
        ];
        let normalized = SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(normalized.pinned_editors, vec!["editor:7:2", "editor:8:3"]);
        assert!(normalized.to_json().unwrap().contains("pinned_editors"));
    }

    #[test]
    fn pinned_editor_moved_between_panes_survives_restart_and_drops_closed_pin() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workbench-layout.json");
        let mut state = sample();
        state.pinned_editors = vec!["editor:7:1".into(), "editor:8:3".into()];
        state.primary_editors.retain(|key| key != "editor:7:1");
        state.secondary_editors.insert(0, "editor:7:1".into());
        state.save_to_path(&path).unwrap();
        let restored = SavedWorkbenchLayoutV1::load_from_path(&path)
            .unwrap()
            .expect("layout persisted");
        assert_eq!(restored.secondary_editors, vec!["editor:7:1", "editor:8:3"]);
        assert_eq!(restored.pinned_editors, vec!["editor:7:1", "editor:8:3"]);
        assert_eq!(
            restored.primary_active_editor.as_deref(),
            Some("editor:7:2")
        );

        let mut closed = restored;
        closed.secondary_editors.retain(|key| key != "editor:7:1");
        closed.pinned_editors.push("editor:7:1".into());
        closed.save_to_path(&path).unwrap();
        let without_closed = SavedWorkbenchLayoutV1::load_from_path(&path)
            .unwrap()
            .expect("layout still persisted");
        assert_eq!(without_closed.pinned_editors, vec!["editor:8:3"]);
        assert_eq!(without_closed.secondary_editors, vec!["editor:8:3"]);
    }

    #[test]
    fn repeated_save_replaces_existing_layout_atomically_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layout.json");
        let mut saved = sample();
        saved.save_to_path(&path).unwrap();
        saved.axis = SavedWorkbenchAxis::Horizontal;
        saved.primary_editors = vec!["editor:7:2".into()];
        saved.primary_active_editor = Some("editor:7:2".into());
        saved.save_to_path(&path).unwrap();
        assert_eq!(
            SavedWorkbenchLayoutV1::load_from_path(&path).unwrap(),
            Some(saved)
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn unknown_version_is_rejected_on_load_and_write() {
        let saved = sample();
        for version in [0_u32, 2, u32::MAX] {
            let mut value: serde_json::Value =
                serde_json::from_str(&saved.to_json().unwrap()).unwrap();
            value["version"] = serde_json::json!(version);
            let text = value.to_string();
            assert!(
                SavedWorkbenchLayoutV1::from_json(&text).is_err(),
                "version {version} must be rejected"
            );
        }
        let mut stamped = saved.clone();
        stamped.version = WORKBENCH_LAYOUT_VERSION + 1;
        assert!(stamped.to_json().is_err());
        let workspace = tempfile::tempdir().unwrap();
        assert!(stamped
            .save_to_path(&workspace.path().join("layout.json"))
            .is_err());
    }

    #[test]
    fn malformed_or_incomplete_json_is_rejected() {
        for text in [
            "",
            "not json",
            "{",
            "[]",
            "null",
            "\"layout\"",
            "42",
            "{\"version\":1}",
            "{\"version\":\"1\"}",
        ] {
            assert!(
                SavedWorkbenchLayoutV1::from_json(text).is_err(),
                "{text:?} must be rejected"
            );
        }
        let mut value: serde_json::Value =
            serde_json::from_str(&sample().to_json().unwrap()).unwrap();
        value["axis"] = serde_json::json!("diagonal");
        assert!(SavedWorkbenchLayoutV1::from_json(&value.to_string()).is_err());
        value["axis"] = serde_json::json!("horizontal");
        value["focused_pane"] = serde_json::json!("middle");
        assert!(SavedWorkbenchLayoutV1::from_json(&value.to_string()).is_err());
    }

    #[test]
    fn duplicate_and_empty_keys_are_normalized() {
        let text = concat!(
            "{\"version\":1,\"split_enabled\":true,\"axis\":\"horizontal\",",
            "\"focused_pane\":\"secondary\",",
            "\"primary_editors\":[\"a\",\"\",\"a\",\"b\",\"a\"],",
            "\"secondary_editors\":[\"a\",\"\",\"b\",\"c\",\"c\"],",
            "\"primary_active_editor\":\"a\",",
            "\"secondary_active_editor\":\"b\"}"
        );
        let saved = SavedWorkbenchLayoutV1::from_json(text).unwrap();
        assert_eq!(saved.primary_editors, ["a", "b"]);
        // "a" and "b" already live in the primary pane; "c" dedupes to one.
        assert_eq!(saved.secondary_editors, ["c"]);
        assert_eq!(saved.primary_active_editor.as_deref(), Some("a"));
        // "b" is not a secondary editor anymore, so the stale active clears.
        assert!(saved.secondary_active_editor.is_none());
        assert_eq!(saved.focused_pane, SavedWorkbenchPane::Secondary);
        assert!(saved.split_enabled);
        let canonical = SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(canonical, saved);

        // A secondary pane emptied by normalization cannot keep focus or an
        // active editor; scalar flags are preserved verbatim.
        let text = concat!(
            "{\"version\":1,\"split_enabled\":false,\"axis\":\"vertical\",",
            "\"focused_pane\":\"secondary\",",
            "\"primary_editors\":[\"x\"],",
            "\"secondary_editors\":[\"\",\"x\",\"x\"],",
            "\"primary_active_editor\":\"ghost\",\"secondary_active_editor\":\"\"}"
        );
        let saved = SavedWorkbenchLayoutV1::from_json(text).unwrap();
        assert!(saved.secondary_editors.is_empty());
        assert!(saved.secondary_active_editor.is_none());
        assert!(saved.primary_active_editor.is_none());
        assert_eq!(saved.focused_pane, SavedWorkbenchPane::Primary);
        assert!(!saved.split_enabled);
        assert_eq!(saved.axis, SavedWorkbenchAxis::Vertical);
    }

    #[test]
    fn missing_file_loads_as_none() {
        let workspace = tempfile::tempdir().unwrap();
        let absent = workspace.path().join("nested").join("layout.json");
        assert!(SavedWorkbenchLayoutV1::load_from_path(&absent)
            .unwrap()
            .is_none());
        let file = workspace.path().join("layout.json");
        assert!(SavedWorkbenchLayoutV1::load_from_path(&file)
            .unwrap()
            .is_none());
    }

    #[test]
    fn unknown_fields_and_host_handles_are_never_round_tripped() {
        let mut value: serde_json::Value =
            serde_json::from_str(&sample().to_json().unwrap()).unwrap();
        value["terminal_handles"] = serde_json::json!(["pty-1", "pty-agent"]);
        value["agent_handles"] = serde_json::json!(["agent-1"]);
        value["future_extension"] = serde_json::json!({"nested": true});
        let saved = SavedWorkbenchLayoutV1::from_json(&value.to_string()).unwrap();
        assert_eq!(saved, sample());
        let emitted = saved.to_json().unwrap();
        assert!(!emitted.contains("pty-1"));
        assert!(!emitted.contains("agent-1"));
        assert!(!emitted.contains("future_extension"));
    }

    #[test]
    fn outside_keys_hold_only_absolute_paths() {
        let path = std::env::temp_dir().join("todo.txt");
        let key = outside_layout_key(&path).unwrap();
        assert_eq!(outside_path_from_layout_key(&key), Some(path.as_path()));
        assert_eq!(outside_layout_key(Path::new("todo.txt")), None);
        assert_eq!(outside_path_from_layout_key("src/main.rs"), None);
        assert_eq!(outside_path_from_layout_key(&format!("{key}\n")), None);
    }

    #[test]
    fn web_preview_layout_deduplicates_pane_membership_and_keeps_valid_pins() {
        let mut saved = sample();
        saved.primary_web_previews = vec!["one".into(), "shared".into(), "one".into()];
        saved.secondary_web_previews = vec!["shared".into(), "two".into(), "".into()];
        saved.pinned_web_previews = vec!["two".into(), "missing".into(), "two".into()];
        saved.primary_active_web_preview = Some("shared".into());
        saved.secondary_active_web_preview = Some("shared".into());

        let saved = SavedWorkbenchLayoutV1::from_json(&saved.to_json().unwrap()).unwrap();
        assert_eq!(saved.primary_web_previews, ["one", "shared"]);
        assert_eq!(saved.secondary_web_previews, ["two"]);
        assert_eq!(saved.pinned_web_previews, ["two"]);
        assert_eq!(saved.primary_active_web_preview.as_deref(), Some("shared"));
        assert_eq!(saved.secondary_active_web_preview, None);
    }
}
