//! Reviewed, per-file resolution of an existing nested Git index conflict.
//! No automatic merge/rebase continuation or commit. The index stages and
//! worktree bytes must still match the explicit review before a write.
use super::{GitActions, git_in_dir};
use crate::git_conflict_compare::GitConflictComparison;
use crate::git_inspect::GitSourceControlScope;
use git2::{IndexEntry, ObjectType, Oid, Repository, RepositoryState};
use std::{fs, io::Read, path::{Path, PathBuf}};

const MAX_REVIEW_BYTES: usize = 64 * 1024;
const MAX_OPERATION_FILE_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopedConflictResolution {
    Ours,
    Theirs,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewedStage {
    oid: Oid,
    mode: u32,
    path: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedConflictReview {
    scope: GitSourceControlScope,
    metadata: PathBuf,
    relative: PathBuf,
    head: Oid,
    head_ref: Option<String>,
    state: RepositoryState,
    operation_files: Vec<(String, Option<Oid>)>,
    stages: [Option<ReviewedStage>; 3],
    working_oid: Oid,
    working_size: usize,
    working_has_markers: bool,
    comparison: GitConflictComparison,
}

fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() || meta.len() > max as u64 {
        return Err("Conflict review requires bounded regular files".into());
    }
    let mut data = Vec::new();
    fs::File::open(path).map_err(|e| e.to_string())?.take(max as u64 + 1)
        .read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.len() != meta.len() as usize || data.len() > max {
        return Err("Conflict file changed during review or exceeds size limit".into());
    }
    Ok(data)
}

fn blob_oid(bytes: &[u8]) -> Result<Oid, String> {
    Oid::hash_object(ObjectType::Blob, bytes).map_err(|e| e.to_string())
}

fn operation_fingerprint(repo: &Repository) -> Result<Vec<(String, Option<Oid>)>, String> {
    // These are read-only, bounded identity checks, never commands or edits
    // to the metadata. Rebase progress can change without changing HEAD.
    let mut out = Vec::new();
    for name in ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "REBASE_HEAD",
        "rebase-merge/head-name", "rebase-merge/onto", "rebase-merge/msgnum",
        "rebase-apply/head-name", "rebase-apply/onto", "rebase-apply/next",
        "sequencer/head", "sequencer/todo"] {
        let path = repo.path().join(name);
        let digest = match fs::symlink_metadata(&path) {
            Ok(_) => Some(blob_oid(&read_bounded(&path, MAX_OPERATION_FILE_BYTES)?)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.to_string()),
        };
        out.push((name.to_owned(), digest));
    }
    Ok(out)
}

fn has_markers(text: &str) -> bool {
    // Include diff3 base and custom conflict-marker-size runs. Conservative
    // false positives are preferable to staging unresolved conflict markers.
    text.lines().any(|line| {
        let line = line.trim_start();
        let Some(first) = line.chars().next() else { return false; };
        matches!(first, '<' | '|' | '=' | '>') &&
            line.chars().take_while(|&c| c == first).count() >= 3
    })
}

fn stage(repo: &Repository, entry: Option<&IndexEntry>, expected: &[u8])
    -> Result<(Option<ReviewedStage>, Option<String>), String> {
    let Some(entry) = entry else { return Ok((None, None)); };
    if entry.path != expected || !matches!(entry.mode, 0o100644 | 0o100755) {
        return Err("Renames, symlinks and submodule conflicts require a dedicated merge tool".into());
    }
    let blob = repo.find_blob(entry.id).map_err(|e| e.to_string())?;
    if blob.content().len() > MAX_REVIEW_BYTES || blob.content().contains(&0) {
        return Err("Binary or oversized conflict requires a dedicated merge tool".into());
    }
    let text = std::str::from_utf8(blob.content()).map_err(|_| "Non-UTF-8 conflict requires a dedicated merge tool")?.to_owned();
    Ok((Some(ReviewedStage { oid: entry.id, mode: entry.mode, path: entry.path.clone() }), Some(text)))
}

impl ScopedConflictReview {
    pub fn scope(&self) -> &GitSourceControlScope { &self.scope }
    pub fn relative(&self) -> &Path { &self.relative }
    pub fn comparison(&self) -> &GitConflictComparison { &self.comparison }
    pub fn can_resolve(&self, resolution: ScopedConflictResolution) -> bool {
        // Do not silently turn a missing stage into a file deletion.
        self.stages[1].is_some() && self.stages[2].is_some()
            && (resolution != ScopedConflictResolution::Manual || !self.working_has_markers)
    }

    pub fn prepare(scope: &GitSourceControlScope, relative: &Path) -> Result<Self, String> {
        let writer = GitActions::open_scoped(scope)?;
        let relative = writer.relative(relative, false)?;
        let path = writer.root.join(&relative);
        let parent = path.parent().ok_or("Missing conflict parent directory")?;
        let owner = Repository::discover(parent).map_err(|e| e.to_string())?;
        if owner.workdir().and_then(|p| dunce::canonicalize(p).ok()).as_ref() != Some(&writer.root) {
            return Err("Conflict belongs to a different repository".into());
        }
        let metadata = dunce::canonicalize(writer.repo.path()).map_err(|e| e.to_string())?;
        let head = writer.repo.head().map_err(|e| e.to_string())?;
        let head_oid = head.peel_to_commit().map_err(|e| e.to_string())?.id();
        let head_ref = head.name().ok().map(|s| s.to_owned());
        let state = writer.repo.state();
        let operation_files = operation_fingerprint(&writer.repo)?;
        let requested = relative.to_str().ok_or("Non-Unicode conflict path")?.replace('\\', "/");
        let mut index = writer.repo.index().map_err(|e| e.to_string())?;
        index.read(true).map_err(|e| e.to_string())?;
        for conflict in index.conflicts().map_err(|e| e.to_string())? {
            let conflict = conflict.map_err(|e| e.to_string())?;
            if ![&conflict.ancestor, &conflict.our, &conflict.their].into_iter().flatten()
                .any(|entry| entry.path == requested.as_bytes()) { continue; }
            let (base, base_text) = stage(&writer.repo, conflict.ancestor.as_ref(), requested.as_bytes())?;
            let (ours, ours_text) = stage(&writer.repo, conflict.our.as_ref(), requested.as_bytes())?;
            let (theirs, theirs_text) = stage(&writer.repo, conflict.their.as_ref(), requested.as_bytes())?;
            let working = read_bounded(&path, MAX_REVIEW_BYTES)?;
            if working.contains(&0) { return Err("Binary conflict worktree is unsupported".into()); }
            let working_text = std::str::from_utf8(&working).map_err(|_| "Non-UTF-8 conflict worktree is unsupported")?;
            let comparison = GitConflictComparison::from_versions(
                scope.to_workspace_relative(&relative).ok_or("Invalid scoped conflict path")?,
                base_text.as_deref(), ours_text.as_deref(), theirs_text.as_deref())?;
            return Ok(Self {
                scope: scope.clone(), metadata, relative, head: head_oid, head_ref,
                state, operation_files, stages: [base, ours, theirs],
                working_oid: blob_oid(&working)?, working_size: working.len(),
                working_has_markers: has_markers(working_text), comparison,
            });
        }
        Err("Selected file no longer has unresolved index stages; refresh Git".into())
    }

    /// An explicit choice replaces only this file and stages the resolution.
    /// Manual mode stages the already reviewed, marker-free working bytes.
    /// Git performs the checkout/filter and index writes; failure after the
    /// checkout is reported as partial completion, never retried silently.
    pub fn apply(&self, scope: &GitSourceControlScope, resolution: ScopedConflictResolution) -> Result<String, String> {
        if scope != &self.scope || !self.can_resolve(resolution) {
            return Err("Conflict choice unavailable in the reviewed repository; refresh first".into());
        }
        if Self::prepare(scope, &self.relative)? != *self {
            return Err("Conflict stages, worktree or operation changed; reopen and review".into());
        }
        let root = scope.repository_root();
        let metadata = self.metadata.to_str().ok_or("Non-Unicode Git metadata path")?;
        let root_name = root.to_str().ok_or("Non-Unicode Git worktree path")?;
        let path = self.relative.to_str().ok_or("Non-Unicode conflict path")?;
        let prefix = ["--literal-pathspecs", "--git-dir", metadata, "--work-tree", root_name];
        let run = |args: &[&str]| {
            let mut argv = prefix.to_vec();
            argv.extend_from_slice(args);
            git_in_dir(root, &argv).map_err(|e| e.to_string())
        };
        match resolution {
            ScopedConflictResolution::Ours | ScopedConflictResolution::Theirs => {
                let side = if resolution == ScopedConflictResolution::Ours { "--ours" } else { "--theirs" };
                run(&["checkout", side, "--", path])
                    .map_err(|e| format!("Conflict checkout refused; inspect the worktree: {e}"))?;
            }
            ScopedConflictResolution::Manual => {}
        }
        // Refuse if the operation or the conflict stages changed while the
        // checkout was executing. The worktree is intentionally different.
        let fresh = Self::prepare(scope, &self.relative).map_err(|e| format!("Review after checkout failed; inspect file before staging: {e}"))?;
        if fresh.scope != self.scope || fresh.metadata != self.metadata || fresh.head != self.head
            || fresh.head_ref != self.head_ref || fresh.state != self.state
            || fresh.operation_files != self.operation_files || fresh.stages != self.stages
            || (resolution == ScopedConflictResolution::Manual && fresh != *self) {
            return Err("Conflict changed before staging; inspect the working file and review again".into());
        }
        // The chosen stage must survive clean filters exactly. For manual
        // input, git add intentionally uses normal Git attributes.
        run(&["add", "--", path]).map_err(|e| format!("Resolution not staged; working file may already contain the chosen side: {e}"))?;
        let writer = GitActions::open_scoped(scope)?;
        if dunce::canonicalize(writer.repo.path()).ok().as_ref() != Some(&self.metadata) {
            return Err("Repository changed after staging; inspect Git status".into());
        }
        let mut index = writer.repo.index().map_err(|e| e.to_string())?;
        index.read(true).map_err(|e| e.to_string())?;
        let entry = index.get_path(&self.relative, 0).ok_or("Resolution stage-zero entry missing; inspect Git status")?;
        let status = writer.repo.status_file(&self.relative).map_err(|e| e.to_string())?;
        if status.contains(git2::Status::CONFLICTED) {
            return Err("Conflict stages still present; inspect Git status".into());
        }
        let chosen = match resolution {
            ScopedConflictResolution::Ours => self.stages[1].as_ref(),
            ScopedConflictResolution::Theirs => self.stages[2].as_ref(),
            ScopedConflictResolution::Manual => None,
        };
        if chosen.is_some_and(|stage| entry.id != stage.oid || entry.mode != stage.mode) {
            return Err("Resolution was staged but Git filters or mode changed the selected version; inspect staged diff".into());
        }
        Ok(format!("Resolved and staged {}; continue the Git operation explicitly", self.relative.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_inspect::GitSourceControlScope;

    fn git(root: &Path, args: &[&str]) -> String {
        git_in_dir(root, args).unwrap()
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, GitSourceControlScope) {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let child = root.join("nested");
        fs::create_dir_all(&child).unwrap();
        for folder in [&root, &child] {
            git(folder, &["init", "--initial-branch=main"]);
            git(folder, &["config", "user.name", "Fixture"]);
            git(folder, &["config", "user.email", "fixture@example.invalid"]);
            git(folder, &["config", "core.autocrlf", "false"]);
            git(folder, &["config", "commit.gpgsign", "false"]);
            fs::write(folder.join("same.txt"), "base\n").unwrap();
            fs::write(folder.join("other.txt"), "base other\n").unwrap();
            git(folder, &["add", "--", "same.txt", "other.txt"]);
            git(folder, &["commit", "-m", "base"]);
            git(folder, &["switch", "-c", "incoming"]);
            fs::write(folder.join("same.txt"), "incoming\n").unwrap();
            fs::write(folder.join("other.txt"), "incoming other\n").unwrap();
            git(folder, &["add", "--", "same.txt", "other.txt"]);
            git(folder, &["commit", "-m", "incoming"]);
            git(folder, &["switch", "main"]);
            fs::write(folder.join("same.txt"), "current\n").unwrap();
            fs::write(folder.join("other.txt"), "current other\n").unwrap();
            git(folder, &["add", "--", "same.txt", "other.txt"]);
            git(folder, &["commit", "-m", "current"]);
            assert!(git_in_dir(folder, &["merge", "--no-edit", "incoming"]).is_err());
        }
        let scope = GitSourceControlScope::new(&root, Some(Path::new("nested"))).unwrap();
        (temp, root, child, scope)
    }

    #[test]
    fn scoped_conflict_choices_keep_parent_and_other_conflict_and_stage_exact_side() {
        let (_temp, root, child, scope) = fixture();
        let parent_index = fs::read(root.join(".git/index")).unwrap();
        let parent_file = fs::read(root.join("same.txt")).unwrap();
        let other_file = fs::read(child.join("other.txt")).unwrap();
        let before_index = fs::read(child.join(".git/index")).unwrap();
        let head = git(&child, &["rev-parse", "HEAD"]);
        let review = ScopedConflictReview::prepare(&scope, Path::new("same.txt")).unwrap();
        assert_eq!(review.comparison().relative, Path::new("nested/same.txt"));
        assert!(review.can_resolve(ScopedConflictResolution::Ours));
        assert!(!review.can_resolve(ScopedConflictResolution::Manual));
        assert_eq!(fs::read(child.join(".git/index")).unwrap(), before_index);
        let parent_scope = GitSourceControlScope::new(&root, None).unwrap();
        assert!(review.apply(&parent_scope, ScopedConflictResolution::Ours).is_err());
        review.apply(&scope, ScopedConflictResolution::Theirs).unwrap();
        assert_eq!(fs::read_to_string(child.join("same.txt")).unwrap(), "incoming\n");
        assert_eq!(git(&child, &["show", ":same.txt"]), "incoming\n");
        assert!(git(&child, &["ls-files", "-u", "--", "same.txt"]).is_empty());
        assert!(!git(&child, &["ls-files", "-u", "--", "other.txt"]).is_empty());
        assert_eq!(fs::read(child.join("other.txt")).unwrap(), other_file);
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), parent_index);
        assert_eq!(fs::read(root.join("same.txt")).unwrap(), parent_file);
        assert_eq!(git(&child, &["rev-parse", "HEAD"]), head);
        let other = ScopedConflictReview::prepare(&scope, Path::new("other.txt")).unwrap();
        other.apply(&scope, ScopedConflictResolution::Ours).unwrap();
        assert_eq!(fs::read_to_string(child.join("other.txt")).unwrap(), "current other\n");
        assert!(git(&child, &["ls-files", "-u"]).is_empty());
        assert!(child.join(".git/MERGE_HEAD").is_file());
        assert!(GitActions::open_scoped(&scope).unwrap().commit("unsafe single-parent").is_err());
        assert_eq!(git(&child, &["rev-parse", "HEAD"]), head);
    }

    #[test]
    fn scoped_conflict_manual_resolution_rejects_markers_and_stale_bytes() {
        let (_temp, _root, child, scope) = fixture();
        let path = Path::new("same.txt");
        let review = ScopedConflictReview::prepare(&scope, path).unwrap();
        assert!(review.apply(&scope, ScopedConflictResolution::Manual).is_err());
        fs::write(child.join(path), "manual final\n").unwrap();
        assert!(review.apply(&scope, ScopedConflictResolution::Ours).is_err());
        let manual = ScopedConflictReview::prepare(&scope, path).unwrap();
        assert!(manual.can_resolve(ScopedConflictResolution::Manual));
        manual.apply(&scope, ScopedConflictResolution::Manual).unwrap();
        assert_eq!(git(&child, &["show", ":same.txt"]), "manual final\n");
        assert_eq!(fs::read_to_string(child.join(path)).unwrap(), "manual final\n");
        assert!(manual.apply(&scope, ScopedConflictResolution::Ours).is_err());
    }

    #[test]
    fn scoped_conflict_refuses_removed_metadata_invalid_and_changed_operation() {
        let (_temp, root, child, scope) = fixture();
        let path = Path::new("same.txt");
        let review = ScopedConflictReview::prepare(&scope, path).unwrap();
        let original = fs::read(child.join(path)).unwrap();
        let parent_index = fs::read(root.join(".git/index")).unwrap();
        assert!(ScopedConflictReview::prepare(&scope, Path::new("../same.txt")).is_err());
        let merge_head = child.join(".git/MERGE_HEAD");
        let contents = fs::read(&merge_head).unwrap();
        fs::write(&merge_head, format!("{}\n", git(&child, &["rev-parse", "HEAD"]).trim())).unwrap();
        assert!(review.apply(&scope, ScopedConflictResolution::Ours).is_err());
        fs::write(&merge_head, contents).unwrap();
        fs::rename(child.join(".git"), child.join(".retired-git")).unwrap();
        assert!(review.apply(&scope, ScopedConflictResolution::Theirs).is_err());
        assert_eq!(fs::read(child.join(path)).unwrap(), original);
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), parent_index);
    }
}
