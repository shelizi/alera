//! Classic-parity Git merge conflict engine for GPUI, reusing `alera-core`
//! Git operations so Classic and GPUI share identical conflict handling,
//! path validation, symlink guards, and `MERGE_MSG` semantics.

use std::path::Path;

use alera_core::git::{
    abort_merge_in_progress, merge_conflict_preview, merge_conflicted_paths, merge_in_progress,
    merge_ref, resolve_merge_conflict, resolve_merge_conflict_content, GitErrorKind,
    GitMergeConflictPreview,
};
use git2::{Oid, Repository, RepositoryState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeHunkChoice {
    Current,
    Incoming,
    BothCurrentFirst,
    BothIncomingFirst,
    Base,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeConflictHunk {
    pub index: usize,
    pub ours_label: String,
    pub ours: String,
    pub base_label: Option<String>,
    pub base: Option<String>,
    pub theirs_label: String,
    pub theirs: String,
    pub choice: Option<MergeHunkChoice>,
}

impl MergeConflictHunk {
    pub fn resolved_text(&self) -> Option<String> {
        Some(match self.choice? {
            MergeHunkChoice::Current => self.ours.clone(),
            MergeHunkChoice::Incoming => self.theirs.clone(),
            MergeHunkChoice::BothCurrentFirst => {
                join_sides(&self.ours, &self.theirs, dominant_eol(&self.ours, &self.theirs))
            }
            MergeHunkChoice::BothIncomingFirst => {
                join_sides(&self.theirs, &self.ours, dominant_eol(&self.ours, &self.theirs))
            }
            MergeHunkChoice::Base => self.base.clone().unwrap_or_default(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeSegment {
    Text(String),
    Conflict(MergeConflictHunk),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeConflictDocument {
    pub segments: Vec<MergeSegment>,
    pub original_text: String,
    pub has_unparseable_markers: bool,
}

impl MergeConflictDocument {
    pub fn hunk_count(&self) -> usize {
        self.segments
            .iter()
            .filter(|segment| matches!(segment, MergeSegment::Conflict(_)))
            .count()
    }

    pub fn resolved_count(&self) -> usize {
        self.segments
            .iter()
            .filter(|segment| matches!(segment, MergeSegment::Conflict(hunk) if hunk.choice.is_some()))
            .count()
    }

    pub fn has_hunks(&self) -> bool {
        self.hunk_count() > 0
    }

    pub fn all_resolved(&self) -> bool {
        !self.has_unparseable_markers
            && self.segments.iter().all(|segment| match segment {
                MergeSegment::Text(_) => true,
                MergeSegment::Conflict(hunk) => hunk.choice.is_some(),
            })
    }

    pub fn resolve_hunk(&mut self, index: usize, choice: Option<MergeHunkChoice>) {
        for segment in &mut self.segments {
            if let MergeSegment::Conflict(hunk) = segment {
                if hunk.index == index {
                    if choice == Some(MergeHunkChoice::Base) && hunk.base.is_none() {
                        return;
                    }
                    hunk.choice = choice;
                    return;
                }
            }
        }
    }

    pub fn resolve_all(&mut self, choice: MergeHunkChoice) {
        for segment in &mut self.segments {
            if let MergeSegment::Conflict(hunk) = segment {
                if choice == MergeHunkChoice::Base && hunk.base.is_none() {
                    continue;
                }
                hunk.choice = Some(choice);
            }
        }
    }

    pub fn build_merged_text(&self) -> Option<String> {
        if !self.all_resolved() {
            return None;
        }
        let mut out = String::new();
        for segment in &self.segments {
            match segment {
                MergeSegment::Text(text) => out.push_str(text),
                MergeSegment::Conflict(hunk) => out.push_str(&hunk.resolved_text()?),
            }
        }
        Some(out)
    }

    pub fn build_draft_text(&self) -> String {
        let eol = if self.original_text.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let mut out = String::new();
        for segment in &self.segments {
            match segment {
                MergeSegment::Text(text) => out.push_str(text),
                MergeSegment::Conflict(hunk) => {
                    if let Some(resolved) = hunk.resolved_text() {
                        out.push_str(&resolved);
                    } else {
                        if hunk.ours_label.is_empty() {
                            out.push_str("<<<<<<<");
                        } else {
                            out.push_str("<<<<<<< ");
                            out.push_str(&hunk.ours_label);
                        }
                        out.push_str(eol);
                        out.push_str(&hunk.ours);
                        if let Some(base) = &hunk.base {
                            if hunk.base_label.as_deref().is_none_or(str::is_empty) {
                                out.push_str("|||||||");
                            } else {
                                out.push_str("||||||| ");
                                out.push_str(hunk.base_label.as_deref().unwrap_or_default());
                            }
                            out.push_str(eol);
                            out.push_str(base);
                        }
                        out.push_str("=======");
                        out.push_str(eol);
                        out.push_str(&hunk.theirs);
                        if hunk.theirs_label.is_empty() {
                            out.push_str(">>>>>>>");
                        } else {
                            out.push_str(">>>>>>> ");
                            out.push_str(&hunk.theirs_label);
                        }
                        out.push_str(eol);
                    }
                }
            }
        }
        out
    }
}

pub fn has_git_conflict_markers(text: &str) -> bool {
    text.split('\n').any(|raw_line| {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        is_marker_line(line, "<<<<<<<")
            || is_marker_line(line, "|||||||")
            || line == "======="
            || is_marker_line(line, ">>>>>>>")
    })
}

pub fn parse_merge_conflict_document(text: &str) -> MergeConflictDocument {
    let lines = split_lines_preserving_endings(text);
    let mut segments = Vec::new();
    let mut plain = String::new();
    let mut hunk_index = 0usize;
    let mut index = 0usize;

    let unparseable = || MergeConflictDocument {
        segments: vec![MergeSegment::Text(text.to_owned())],
        original_text: text.to_owned(),
        has_unparseable_markers: true,
    };

    while index < lines.len() {
        let line = lines[index];
        let Some(ours_label) = match_marker(line, "<<<<<<<") else {
            if is_any_other_marker(line) {
                return unparseable();
            }
            plain.push_str(line);
            index += 1;
            continue;
        };

        let mut ours = String::new();
        let mut base_label = None;
        let mut base: Option<String> = None;
        let mut theirs = String::new();
        let mut theirs_label = String::new();
        let mut section = ConflictSection::Ours;
        let mut scan = index + 1;
        let mut closed = false;

        while scan < lines.len() {
            let candidate = lines[scan];
            if match_marker(candidate, "<<<<<<<").is_some() {
                return unparseable();
            }
            if let Some(label) = match_marker(candidate, "|||||||") {
                if section != ConflictSection::Ours {
                    return unparseable();
                }
                base_label = Some(label);
                base = Some(String::new());
                section = ConflictSection::Base;
                scan += 1;
                continue;
            }
            if is_equals_marker(candidate) {
                if section == ConflictSection::Theirs {
                    return unparseable();
                }
                section = ConflictSection::Theirs;
                scan += 1;
                continue;
            }
            if let Some(label) = match_marker(candidate, ">>>>>>>") {
                if section != ConflictSection::Theirs {
                    return unparseable();
                }
                theirs_label = label;
                closed = true;
                scan += 1;
                break;
            }
            match section {
                ConflictSection::Ours => ours.push_str(candidate),
                ConflictSection::Base => {
                    if let Some(buffer) = &mut base {
                        buffer.push_str(candidate);
                    }
                }
                ConflictSection::Theirs => theirs.push_str(candidate),
            }
            scan += 1;
        }

        if !closed {
            return unparseable();
        }
        if !plain.is_empty() {
            segments.push(MergeSegment::Text(std::mem::take(&mut plain)));
        }
        segments.push(MergeSegment::Conflict(MergeConflictHunk {
            index: hunk_index,
            ours_label,
            ours,
            base_label,
            base,
            theirs_label,
            theirs,
            choice: None,
        }));
        hunk_index += 1;
        index = scan;
    }

    if !plain.is_empty() {
        segments.push(MergeSegment::Text(plain));
    }
    MergeConflictDocument {
        segments,
        original_text: text.to_owned(),
        has_unparseable_markers: false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConflictSection {
    Ours,
    Base,
    Theirs,
}

fn split_lines_preserving_endings(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut start = 0usize;
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            lines.push(&text[start..=idx]);
            start = idx + 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn strip_eol(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn is_marker_line(stripped: &str, marker: &str) -> bool {
    stripped == marker || stripped.starts_with(&format!("{marker} "))
}

fn match_marker(line: &str, marker: &str) -> Option<String> {
    let stripped = strip_eol(line);
    if stripped == marker {
        return Some(String::new());
    }
    stripped
        .strip_prefix(marker)
        .and_then(|rest| rest.strip_prefix(' '))
        .map(|label| label.trim().to_owned())
}

fn is_equals_marker(line: &str) -> bool {
    strip_eol(line) == "======="
}

fn is_any_other_marker(line: &str) -> bool {
    match_marker(line, "|||||||").is_some()
        || is_equals_marker(line)
        || match_marker(line, ">>>>>>>").is_some()
}

fn dominant_eol(a: &str, b: &str) -> &'static str {
    if a.contains("\r\n") || b.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn join_sides(first: &str, second: &str, eol: &str) -> String {
    if first.is_empty() {
        return second.to_owned();
    }
    if second.is_empty() {
        return first.to_owned();
    }
    if first.ends_with('\n') {
        format!("{first}{second}")
    } else {
        format!("{first}{eol}{second}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeStateSnapshot {
    pub in_progress: bool,
    pub branch: String,
    pub conflicted_paths: Vec<String>,
    pub merge_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeStartOutcome {
    Merged(Option<String>),
    Conflicted { message: String },
}

pub fn preview_has_deleted_side(preview: &GitMergeConflictPreview) -> bool {
    !preview.is_binary && !preview.is_special && (preview.ours.is_none() || preview.theirs.is_none())
}

pub fn read_cleaned_merge_message(repo: &Repository) -> Option<String> {
    if repo.state() != RepositoryState::Merge {
        return None;
    }
    let raw = repo
        .message()
        .ok()
        .or_else(|| std::fs::read_to_string(repo.path().join("MERGE_MSG")).ok())?;
    let cleaned = raw
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub fn read_merge_state(root: &Path) -> Result<MergeStateSnapshot, String> {
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    let repo = Repository::discover(root).map_err(|error| error.to_string())?;
    let in_progress = merge_in_progress(root_str).map_err(|error| error.to_string())?;
    let conflicted_paths = if in_progress {
        merge_conflicted_paths(root_str).map_err(|error| error.to_string())?
    } else {
        Vec::new()
    };
    let branch = repo
        .head()
        .ok()
        .and_then(|head| head.shorthand().ok().map(str::to_owned))
        .unwrap_or_else(|| "HEAD".to_owned());
    let merge_message = read_cleaned_merge_message(&repo);
    Ok(MergeStateSnapshot {
        in_progress,
        branch,
        conflicted_paths,
        merge_message,
    })
}

pub fn start_merge_allowing_conflicts(
    root: &Path,
    reference: &str,
) -> Result<MergeStartOutcome, String> {
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    match merge_ref(root_str, reference) {
        Ok(commit_id) => Ok(MergeStartOutcome::Merged(commit_id)),
        Err(error) if error.kind == GitErrorKind::Conflict => {
            if merge_in_progress(root_str).unwrap_or(false) {
                Ok(MergeStartOutcome::Conflicted {
                    message: error.context,
                })
            } else {
                Err(error.context)
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

pub fn load_conflict_preview(
    root: &Path,
    file_path: &str,
) -> Result<GitMergeConflictPreview, String> {
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    merge_conflict_preview(root_str, file_path).map_err(|error| error.to_string())
}

pub fn resolve_conflict_side(root: &Path, file_path: &str, ours: bool) -> Result<(), String> {
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    resolve_merge_conflict(root_str, file_path, ours).map_err(|error| error.to_string())
}

pub fn resolve_conflict_text(root: &Path, file_path: &str, content: &str) -> Result<(), String> {
    if has_git_conflict_markers(content) {
        return Err("Conflict markers are still present in the editor.".into());
    }
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    resolve_merge_conflict_content(root_str, file_path, content).map_err(|error| error.to_string())
}

pub fn abort_merge(root: &Path) -> Result<(), String> {
    let root_str = root.to_str().ok_or("Non-UTF-8 workspace path")?;
    abort_merge_in_progress(root_str).map_err(|error| error.to_string())
}

/// Completes an in-progress merge once all conflict stages are cleared.
/// Permits a merge commit whose tree matches HEAD (for example when accepting
/// Current for every conflict) so both merge parents are recorded.
pub fn complete_merge_commit(root: &Path, message: &str) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() || message.len() > crate::git_actions::MAX_COMMIT_MESSAGE_BYTES || message.contains('\0') {
        return Err("Commit message is required to complete the merge.".into());
    }
    let repo = Repository::discover(root).map_err(|error| error.to_string())?;
    if repo.state() != RepositoryState::Merge {
        return Err("No merge is in progress.".into());
    }
    let mut index = repo.index().map_err(|error| error.to_string())?;
    if index.has_conflicts() {
        return Err("Resolve merge conflicts before completing the merge.".into());
    }
    let head = repo
        .head()
        .map_err(|error| error.to_string())?
        .peel_to_commit()
        .map_err(|error| error.to_string())?;
    let merge_head_contents = std::fs::read_to_string(repo.path().join("MERGE_HEAD"))
        .map_err(|error| error.to_string())?;
    let mut parents = vec![head];
    for line in merge_head_contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let oid = Oid::from_str(trimmed).map_err(|error| error.to_string())?;
        parents.push(repo.find_commit(oid).map_err(|error| error.to_string())?);
    }
    let tree_oid = index.write_tree().map_err(|error| error.to_string())?;
    let tree = repo.find_tree(tree_oid).map_err(|error| error.to_string())?;
    let signature = repo
        .signature()
        .map_err(|_| "Configure Git user.name and user.email before committing.".to_owned())?;
    let parent_refs = parents.iter().collect::<Vec<_>>();
    let commit_oid = repo
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parent_refs,
        )
        .map_err(|error| error.to_string())?;
    repo.cleanup_state().map_err(|error| error.to_string())?;
    Ok(commit_oid.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    #[allow(clippy::disallowed_methods)]
    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "core.autocrlf=false"])
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .status()
            .expect("git runs");
        assert!(status.success(), "git {:?} failed", args);
    }

    fn init_conflict_repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        git(dir.path(), &["init", "-b", "main"]);
        git(dir.path(), &["config", "user.name", "Test"]);
        git(dir.path(), &["config", "user.email", "test@example.com"]);
        git(dir.path(), &["config", "core.autocrlf", "false"]);
        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("src/app.txt"), "base\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-m", "initial"]);
        git(dir.path(), &["checkout", "-b", "feature"]);
        fs::write(dir.path().join("src/app.txt"), "feature\n").unwrap();
        git(dir.path(), &["commit", "-am", "feature"]);
        git(dir.path(), &["checkout", "main"]);
        fs::write(dir.path().join("src/app.txt"), "main\n").unwrap();
        git(dir.path(), &["commit", "-am", "main"]);
        dir
    }

    #[test]
    fn parses_two_way_and_diff3_conflicts_and_detects_malformed_markers() {
        let input = "top\r\n<<<<<<< HEAD\r\nours\r\n||||||| base\r\nold\r\n=======\r\ntheirs\r\n>>>>>>> feature\r\nbottom\r\n";
        let mut doc = parse_merge_conflict_document(input);
        assert!(!doc.has_unparseable_markers);
        assert_eq!(doc.hunk_count(), 1);
        assert_eq!(doc.build_draft_text(), input);
        doc.resolve_hunk(0, Some(MergeHunkChoice::BothCurrentFirst));
        assert_eq!(
            doc.build_merged_text().as_deref(),
            Some("top\r\nours\r\ntheirs\r\nbottom\r\n")
        );

        let nested = "<<<<<<< HEAD\n<<<<<<< inner\na\n=======\nb\n>>>>>>> f\n";
        assert!(parse_merge_conflict_document(nested).has_unparseable_markers);
        assert!(has_git_conflict_markers("||||||| base\n"));
        assert!(!has_git_conflict_markers("========\n"));
    }

    #[test]
    fn preview_has_deleted_side_excludes_binary_and_special() {
        let binary = GitMergeConflictPreview {
            base: None,
            ours: None,
            theirs: None,
            worktree: None,
            is_binary: true,
            is_special: false,
        };
        assert!(!preview_has_deleted_side(&binary));

        let deleted = GitMergeConflictPreview {
            base: Some("old\n".into()),
            ours: None,
            theirs: Some("new\n".into()),
            worktree: Some("new\n".into()),
            is_binary: false,
            is_special: false,
        };
        assert!(preview_has_deleted_side(&deleted));
    }

    #[test]
    fn end_to_end_conflict_merge_custom_content_and_accept_current_commit() {
        let dir = init_conflict_repo();
        let outcome = start_merge_allowing_conflicts(dir.path(), "feature").unwrap();
        assert!(matches!(outcome, MergeStartOutcome::Conflicted { .. }));

        let state = read_merge_state(dir.path()).unwrap();
        assert!(state.in_progress);
        assert_eq!(state.conflicted_paths, vec!["src/app.txt".to_string()]);
        assert!(state
            .merge_message
            .as_deref()
            .is_some_and(|message| message.contains("feature")));

        let preview = load_conflict_preview(dir.path(), "src/app.txt").unwrap();
        assert!(preview.worktree.as_deref().is_some_and(has_git_conflict_markers));
        assert!(resolve_conflict_text(
            dir.path(),
            "src/app.txt",
            preview.worktree.as_deref().unwrap()
        )
        .is_err());

        // Accept current side only so the resulting tree matches HEAD.
        resolve_conflict_side(dir.path(), "src/app.txt", true).unwrap();
        let after_resolve = read_merge_state(dir.path()).unwrap();
        assert!(after_resolve.in_progress);
        assert!(after_resolve.conflicted_paths.is_empty());

        let oid = complete_merge_commit(dir.path(), after_resolve.merge_message.unwrap().as_str())
            .unwrap();
        let repo = Repository::open(dir.path()).unwrap();
        let commit = repo.find_commit(Oid::from_str(&oid).unwrap()).unwrap();
        assert_eq!(commit.parent_count(), 2);
        assert_eq!(repo.state(), RepositoryState::Clean);
    }

    #[test]
    fn custom_merged_content_and_abort_restore_pre_merge_state() {
        let dir = init_conflict_repo();
        assert!(matches!(
            start_merge_allowing_conflicts(dir.path(), "feature").unwrap(),
            MergeStartOutcome::Conflicted { .. }
        ));
        resolve_conflict_text(dir.path(), "src/app.txt", "main\nfeature\n").unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("src/app.txt")).unwrap(),
            "main\nfeature\n"
        );
        abort_merge(dir.path()).unwrap();
        let state = read_merge_state(dir.path()).unwrap();
        assert!(!state.in_progress);
        assert!(state.conflicted_paths.is_empty());
        assert_eq!(
            fs::read_to_string(dir.path().join("src/app.txt")).unwrap(),
            "main\n"
        );
    }
}
