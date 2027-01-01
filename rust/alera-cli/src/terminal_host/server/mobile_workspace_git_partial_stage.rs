//! Reviewed partial index edits. No client-supplied patch, command or blob.
use super::*;
use alera_core::git_diff_mode::worktree_file_mode;
use alera_core::workspace_files::read_workspace_text_snapshot_from_root;
use git2::{AttrCheckFlags, AttrValue, IndexTime, Patch, RepositoryState};
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};

const INDEX_LIMIT: u64 = 64 * 1024 * 1024;
const CHOICES_LIMIT: usize = 128;
const CHOICE_BYTES: usize = 64 * 1024;

fn invalid() -> HostError {
    HostError::state("Partial staging requires a complete ordinary tracked UTF-8 file with unchanged mode and literal Git content; refresh or use desktop Git.")
}
fn stale() -> HostError {
    HostError::state("The Git index, HEAD or selected diff changed. Review the change again.")
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn hex_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    workspace_id: String,
    relative_path: String,
    area: Area,
    full_context: bool,
    patch_sha256: String,
    anchor: Anchor,
    line_index: Option<usize>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Area {
    Staged,
    Unstaged,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Anchor {
    side: Side,
    line: usize,
    text: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Side {
    Before,
    After,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviewRequest {
    selection: Selection,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyRequest {
    selection: Selection,
    expected_token: String,
    confirmed: bool,
}

impl Selection {
    fn validate(&self) -> HostResult<()> {
        if self.workspace_id.is_empty()
            || self.workspace_id.len() > 1024
            || self.relative_path.is_empty()
            || self.relative_path.len() > 4096
            || self.anchor.line == 0
            || self.anchor.line > 1024 * 1024
            || self.anchor.text.len() > 4096
            || self.anchor.text.contains(['\0', '\n', '\r', '\u{fffd}'])
            || !self.anchor.text.starts_with(match self.anchor.side {
                Side::Before => '-',
                Side::After => '+',
            })
            || !hex_hash(&self.patch_sha256)
            || self.line_index.is_some_and(|i| i >= CHOICES_LIMIT)
        {
            return Err(HostError::format("Invalid partial Git selection."));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Block {
    old_start: usize,
    new_start: usize,
    old: Vec<Vec<u8>>,
    new: Vec<Vec<u8>>,
}
impl Block {
    fn matches(&self, anchor: &Anchor) -> bool {
        let (start, lines, prefix) = match anchor.side {
            Side::Before => (self.old_start, &self.old, b'-'),
            Side::After => (self.new_start, &self.new, b'+'),
        };
        let Some(i) = anchor.line.checked_sub(start + 1) else {
            return false;
        };
        lines.get(i).is_some_and(|line| {
            let text = display(line);
            anchor.text.as_bytes().first() == Some(&prefix)
                && anchor.text.as_bytes().get(1..) == Some(text)
        })
    }
    fn choices(&self) -> HostResult<Vec<Value>> {
        if !self.old.is_empty() && !self.new.is_empty() && self.old.len() != self.new.len() {
            return Ok(Vec::new());
        }
        let count = self.old.len().max(self.new.len());
        if count > CHOICES_LIMIT
            || self
                .old
                .iter()
                .chain(&self.new)
                .any(|line| line.len() > 4096)
            || self
                .old
                .iter()
                .chain(&self.new)
                .map(Vec::len)
                .sum::<usize>()
                > CHOICE_BYTES
        {
            return Ok(Vec::new());
        }
        (0..count)
            .map(|i| {
                let before = self
                    .old
                    .get(i)
                    .map(|line| std::str::from_utf8(display(line)))
                    .transpose()
                    .map_err(|_| invalid())?;
                let after = self
                    .new
                    .get(i)
                    .map(|line| std::str::from_utf8(display(line)))
                    .transpose()
                    .map_err(|_| invalid())?;
                Ok(json!({"index":i,"before":before,"after":after}))
            })
            .collect()
    }
}
fn display(line: &[u8]) -> &[u8] {
    if let Some(line) = line.strip_suffix(b"\n") {
        line.strip_suffix(b"\r").unwrap_or(line)
    } else {
        line
    }
}

struct Hunk {
    old_start: usize,
    new_start: usize,
    old: Vec<Vec<u8>>,
    new: Vec<Vec<u8>>,
    blocks: Vec<Block>,
}

fn start(line: u32, count: u32) -> HostResult<usize> {
    (line as usize)
        .checked_sub(usize::from(count != 0))
        .ok_or_else(invalid)
}

// Read the actual libgit2 source lines, not the lossy display text or a
// caller-supplied patch. EOF annotations do not terminate a source block.
/// `workdir` is given when the new side of the diff is the worktree.
fn hunks(
    diff: &git2::Diff<'_>,
    path: &Path,
    workdir: Option<&Path>,
) -> HostResult<Vec<Hunk>> {
    if diff.deltas().len() != 1
        || diff.deltas().any(|delta| {
            delta.status() != Delta::Modified
                || delta.old_file().path() != Some(path)
                || delta.new_file().path() != Some(path)
                || delta.old_file().mode() != worktree_file_mode(&delta.new_file(), workdir)
                || !matches!(
                    delta.old_file().mode(),
                    git2::FileMode::Blob | git2::FileMode::BlobExecutable
                )
        })
    {
        return Err(invalid());
    }
    let patch = Patch::from_diff(diff, 0)
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    let mut result = Vec::new();
    let mut total = 0usize;
    for n in 0..patch.num_hunks() {
        let (header, lines) = patch.hunk(n).map_err(|_| invalid())?;
        let mut hunk = Hunk {
            old_start: start(header.old_start(), header.old_lines())?,
            new_start: start(header.new_start(), header.new_lines())?,
            old: Vec::new(),
            new: Vec::new(),
            blocks: Vec::new(),
        };
        let mut in_change = false;
        for i in 0..lines {
            let line = patch.line_in_hunk(n, i).map_err(|_| invalid())?;
            let kind = line.origin();
            if matches!(kind, '=' | '>' | '<') {
                continue;
            }
            if !matches!(kind, ' ' | '-' | '+') {
                return Err(invalid());
            }
            let bytes = line.content();
            total = total.checked_add(bytes.len() + 1).ok_or_else(invalid)?;
            if total > MAX_MOBILE_GIT_DIFF_BYTES
                || bytes.contains(&0)
                || std::str::from_utf8(bytes).is_err()
            {
                return Err(invalid());
            }
            if kind == ' ' {
                in_change = false;
            } else {
                if !in_change {
                    hunk.blocks.push(Block {
                        old_start: hunk.old_start + hunk.old.len(),
                        new_start: hunk.new_start + hunk.new.len(),
                        old: Vec::new(),
                        new: Vec::new(),
                    });
                    in_change = true;
                }
                let block = hunk.blocks.last_mut().ok_or_else(invalid)?;
                if kind == '-' {
                    if !block.new.is_empty() {
                        return Err(invalid());
                    }
                    block.old.push(bytes.to_vec());
                } else {
                    block.new.push(bytes.to_vec());
                }
            }
            if kind != '+' {
                if line.old_lineno().map(|x| x as usize)
                    != Some(hunk.old_start + hunk.old.len() + 1)
                {
                    return Err(invalid());
                }
                hunk.old.push(bytes.to_vec());
            }
            if kind != '-' {
                if line.new_lineno().map(|x| x as usize)
                    != Some(hunk.new_start + hunk.new.len() + 1)
                {
                    return Err(invalid());
                }
                hunk.new.push(bytes.to_vec());
            }
        }
        if hunk.old.len() != header.old_lines() as usize
            || hunk.new.len() != header.new_lines() as usize
            || hunk.blocks.is_empty()
        {
            return Err(invalid());
        }
        result.push(hunk);
    }
    if result.is_empty() {
        return Err(invalid());
    }
    Ok(result)
}

fn exact_block(hunks: &[Hunk], anchor: &Anchor) -> HostResult<Block> {
    let mut found = hunks
        .iter()
        .flat_map(|h| &h.blocks)
        .filter(|b| b.matches(anchor));
    let block = found.next().ok_or_else(stale)?;
    if found.next().is_some() {
        return Err(invalid());
    }
    Ok(block.clone())
}
fn candidate(hunk: &Hunk, block: &Block, area: Area, line: Option<usize>) -> HostResult<Vec<u8>> {
    let (baseline, start, remove, insert) = match area {
        Area::Unstaged => (&hunk.old, block.old_start, &block.old, &block.new),
        Area::Staged => (&hunk.new, block.new_start, &block.new, &block.old),
    };
    let (offset, count, replacement) = if let Some(i) = line {
        if block.choices()?.get(i).is_none() {
            return Err(invalid());
        }
        (
            start + if remove.is_empty() { 0 } else { i },
            usize::from(!remove.is_empty()),
            insert
                .get(i)
                .map(Vec::as_slice)
                .unwrap_or_default()
                .to_vec(),
        )
    } else {
        (start, remove.len(), insert.concat())
    };
    let end = offset.checked_add(count).ok_or_else(invalid)?;
    if end > baseline.len()
        || (!replacement.is_empty() && end < baseline.len() && !replacement.ends_with(b"\n"))
        || (!replacement.is_empty() && offset > 0 && !baseline[offset - 1].ends_with(b"\n"))
    {
        return Err(invalid());
    }
    let mut bytes = baseline[..offset].concat();
    bytes.extend_from_slice(&replacement);
    bytes.extend(baseline[end..].iter().flatten());
    if bytes.len() > MAX_REMOTE_EDIT_BYTES || bytes == baseline.concat() {
        return Err(invalid());
    }
    Ok(bytes)
}

fn regular_file(path: &Path) -> HostResult<fs::Metadata> {
    let meta = fs::symlink_metadata(path).map_err(|_| invalid())?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err(invalid());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(invalid());
        }
    }
    Ok(meta)
}
fn index_bytes(path: &Path) -> HostResult<Vec<u8>> {
    use std::io::Read;
    if regular_file(path)?.len() > INDEX_LIMIT {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| invalid())?
        .take(INDEX_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid())?;
    if bytes.len() as u64 > INDEX_LIMIT {
        return Err(invalid());
    }
    Ok(bytes)
}

fn blob(repo: &Repository, id: Oid) -> HostResult<Vec<u8>> {
    let (size, kind) = repo
        .odb()
        .map_err(|_| invalid())?
        .read_header(id)
        .map_err(|_| invalid())?;
    if kind != git2::ObjectType::Blob || size > MAX_REMOTE_EDIT_BYTES {
        return Err(invalid());
    }
    let blob = repo.find_blob(id).map_err(|_| invalid())?;
    if blob.is_binary()
        || blob.content().contains(&0)
        || std::str::from_utf8(blob.content()).is_err()
    {
        return Err(invalid());
    }
    Ok(blob.content().to_vec())
}

fn head_identity(repo: &Repository) -> HostResult<(String, Oid)> {
    if repo.state() != RepositoryState::Clean {
        return Err(invalid());
    }
    let head = repo.head().map_err(|_| invalid())?;
    Ok((
        head.name().map_err(|_| invalid())?.to_owned(),
        head.peel_to_commit().map_err(|_| invalid())?.id(),
    ))
}

struct Prepared {
    index: Vec<u8>,
    index_path: PathBuf,
    head: (String, Oid),
    entry: git2::IndexEntry,
    candidate: Vec<u8>,
    working: Option<Vec<u8>>,
    block: Block,
    token: String,
}

fn prepare(
    root: &WorkspaceFileRoot,
    repo: &Repository,
    selection: &Selection,
    owner: u64,
    instance: &str,
) -> HostResult<Prepared> {
    selection.validate()?;
    let path = Path::new(&selection.relative_path);
    let head = head_identity(repo)?;
    let mut index = repo.index().map_err(|_| invalid())?;
    let index_path = repo.path().join("index");
    if index.path().is_none_or(|p| p != index_path) {
        return Err(invalid());
    }
    let original = index_bytes(&index_path)?;
    index.read(true).map_err(|_| invalid())?;
    if index.has_conflicts() {
        return Err(invalid());
    }
    let entry = index.get_path(path, 0).ok_or_else(invalid)?;
    if !matches!(entry.mode, 0o100644 | 0o100755)
        || entry.flags & 0xb000 != 0
        || entry.flags_extended != 0
        || entry.path != selection.relative_path.as_bytes()
    {
        return Err(invalid());
    }
    let indexed = blob(repo, entry.id)?;
    let tree = repo
        .find_commit(head.1)
        .and_then(|c| c.tree())
        .map_err(|_| invalid())?;
    let (old, new, working) = match selection.area {
        Area::Staged => {
            let previous = tree.get_path(path).map_err(|_| invalid())?;
            if previous.filemode() as u32 != entry.mode {
                return Err(invalid());
            }
            (blob(repo, previous.id())?, indexed, None)
        }
        Area::Unstaged => {
            // Never run repository filters or guess an encoded checkout.
            for attr in [
                "filter",
                "working-tree-encoding",
                "ident",
                "eol",
                "crlf",
                "text",
            ] {
                let value = repo
                    .get_attr_bytes(path, attr, AttrCheckFlags::FILE_THEN_INDEX)
                    .map_err(|_| invalid())?;
                if !matches!(AttrValue::from_bytes(value), AttrValue::Unspecified) {
                    return Err(invalid());
                }
            }
            let working = read_workspace_text_snapshot_from_root(
                root,
                &selection.relative_path,
                MAX_REMOTE_EDIT_BYTES as u64,
            )
            .map_err(workspace_file_error)?
            .ok_or_else(invalid)?
            .into_bytes();
            (indexed, working.clone(), Some(working))
        }
    };
    let diff_for = |full| {
        let mut options = mobile_git_diff_options(&selection.relative_path, full);
        match selection.area {
            Area::Unstaged => repo.diff_index_to_workdir(Some(&index), Some(&mut options)),
            Area::Staged => repo.diff_tree_to_index(Some(&tree), Some(&index), Some(&mut options)),
        }
        .map_err(|_| invalid())
    };
    let workdir = match selection.area {
        Area::Unstaged => repo.workdir(),
        Area::Staged => None,
    };
    let visible = diff_for(selection.full_context)?;
    let (printed, truncated) =
        mobile_workspace_git_patch_budget::print(&visible, MAX_MOBILE_GIT_DIFF_BYTES, |_| true)
            .map_err(|_| invalid())?;
    if truncated
        || std::str::from_utf8(&printed).is_err()
        || digest(&printed) != selection.patch_sha256
    {
        return Err(stale());
    }
    let block = exact_block(&hunks(&visible, path, workdir)?, &selection.anchor)?;
    let complete = if selection.full_context {
        hunks(&visible, path, workdir)?
    } else {
        let diff = diff_for(true)?;
        hunks(&diff, path, workdir)?
    };
    if complete.len() != 1 {
        return Err(invalid());
    }
    let full = &complete[0];
    if full.old_start != 0
        || full.new_start != 0
        || full.old.concat() != old
        || full.new.concat() != new
        || !full.blocks.contains(&block)
    {
        return Err(invalid());
    }
    let candidate = candidate(full, &block, selection.area, selection.line_index)?;
    if index_bytes(&index_path)? != original || head_identity(repo)? != head {
        return Err(stale());
    }
    let token = digest(
        &serde_json::to_vec(&json!([
            "mobile-partial-index-v1",
            owner,
            instance,
            root.canonical_path().to_string_lossy(),
            selection,
            head.0,
            head.1.to_string(),
            digest(&original),
            digest(&old),
            digest(&new),
            digest(&candidate)
        ]))
        .map_err(|_| invalid())?,
    );
    Ok(Prepared {
        index: original,
        index_path,
        head,
        entry,
        candidate,
        working,
        block,
        token,
    })
}

// Standard Git lock-file transaction. Build the new serialized index in an
// isolated sibling directory; publish through the original index.lock only
// after the exact reviewed bytes, HEAD and selected source still match.
struct IndexLock {
    path: PathBuf,
    file: Option<fs::File>,
    published: bool,
}
impl IndexLock {
    fn acquire(index: &Path) -> HostResult<Self> {
        let path = index.with_file_name("index.lock");
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| {
                HostError::state("Git index is busy. Review again after the other writer finishes.")
            })?;
        Ok(Self {
            path,
            file: Some(file),
            published: false,
        })
    }
    fn publish(mut self, index: &Path, bytes: &[u8]) -> HostResult<()> {
        // Do not broaden the original index file's access permissions.
        let permissions = regular_file(index)?.permissions();
        let mut file = self.file.take().ok_or_else(invalid)?;
        file.set_permissions(permissions).map_err(|_| invalid())?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| invalid())?;
        drop(file);
        fs::rename(&self.path, index)
            .map_err(|_| HostError::state("Git index replacement failed."))?;
        self.published = true;
        Ok(())
    }
}
impl Drop for IndexLock {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.published {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn apply(
    root: &WorkspaceFileRoot,
    repo: &Repository,
    selection: &Selection,
    owner: u64,
    instance: &str,
    expected: &str,
) -> HostResult<String> {
    let index_path = repo.path().join("index");
    let lock = IndexLock::acquire(&index_path)?;
    let prepared = prepare(root, repo, selection, owner, instance)?;
    if prepared.token != expected || prepared.index_path != index_path {
        return Err(stale());
    }
    let target = repo.blob(&prepared.candidate).map_err(|_| invalid())?;
    let temp = tempfile::tempdir_in(repo.path()).map_err(|_| invalid())?;
    let private_path = temp.path().join("index");
    fs::write(&private_path, &prepared.index).map_err(|_| invalid())?;
    let mut candidate = Index::open(&private_path).map_err(|_| invalid())?;
    // Compare semantic entries after the private index is serialized. Some
    // index metadata/cache extensions may be recomputed by libgit2, but no
    // unrelated entry or its staging/extended flags may change.
    let entries = |index: &Index| {
        index
            .iter()
            .map(|entry| {
                (
                    entry.path,
                    entry.id,
                    entry.mode,
                    entry.flags & 0xb000,
                    entry.flags_extended & 0x6000,
                )
            })
            .collect::<Vec<_>>()
    };
    let mut expected_entries = entries(&candidate);
    let mut entry = prepared.entry;
    let expected_entry = expected_entries
        .iter_mut()
        .find(|other| other.0 == entry.path)
        .ok_or_else(stale)?;
    if expected_entry.1 != entry.id {
        return Err(stale());
    }
    expected_entry.1 = target;
    entry.id = target;
    entry.ctime = IndexTime::new(0, 0);
    entry.mtime = IndexTime::new(0, 0);
    entry.dev = 0;
    entry.ino = 0;
    entry.uid = 0;
    entry.gid = 0;
    entry.file_size = 0;
    candidate
        .add(&entry)
        .and_then(|_| candidate.write())
        .map_err(|_| invalid())?;
    candidate.read(true).map_err(|_| invalid())?;
    if entries(&candidate) != expected_entries {
        return Err(invalid());
    }
    let bytes = index_bytes(&private_path)?;
    if index_bytes(&index_path)? != prepared.index || head_identity(repo)? != prepared.head {
        return Err(stale());
    }
    if let Some(working) = prepared.working {
        let fresh = read_workspace_text_snapshot_from_root(
            root,
            &selection.relative_path,
            MAX_REMOTE_EDIT_BYTES as u64,
        )
        .map_err(workspace_file_error)?
        .ok_or_else(stale)?;
        if fresh.as_bytes() != working {
            return Err(stale());
        }
    }
    lock.publish(&index_path, &bytes)?;
    Ok(target.to_string())
}

pub(super) async fn handle(
    owner: u64,
    store: &RuntimeStore,
    operation: MobileWorkspaceFileOperation,
    payload: &Value,
) -> HostResult<Value> {
    let (selection, expected) =
        if operation == MobileWorkspaceFileOperation::WorkspaceGitPartialStageApply {
            let request: ApplyRequest = serde_json::from_value(payload.clone())
                .map_err(|_| HostError::format("Invalid partial Git apply request."))?;
            if !request.confirmed || !hex_hash(&request.expected_token) {
                return Err(HostError::format(
                    "Partial staging requires explicit confirmation.",
                ));
            }
            (request.selection, Some(request.expected_token))
        } else {
            let request: ReviewRequest = serde_json::from_value(payload.clone())
                .map_err(|_| HostError::format("Invalid partial Git review request."))?;
            (request.selection, None)
        };
    selection.validate()?;
    let workspace =
        workspace_for_mobile_file_request(store, &json!({"workspaceId":selection.workspace_id}))
            .await?;
    if workspace.status != alera_core::runtime::WorkspaceStatus::Active
        || workspace.archived_at.is_some()
    {
        return Err(invalid());
    }
    let roots = known_workspace_paths(store).await?;
    spawn_blocking_workspace("Reviewed partial Git staging", move || {
        let root = open_validated_mobile_workspace_root(&workspace.path, roots.clone())?;
        let registered: Vec<_> = roots
            .iter()
            .filter_map(|p| dunce::canonicalize(p).ok())
            .collect();
        if !mobile_workspace_git_ai_review::path_allowed(
            root.canonical_path(),
            &registered,
            Path::new(&selection.relative_path),
        ) {
            return Err(invalid());
        }
        let repo = open_mobile_git_repository(root.canonical_path())?;
        if let Some(expected) = expected {
            let oid = apply(
                &root,
                &repo,
                &selection,
                owner,
                &workspace.instance_id,
                &expected,
            )?;
            Ok(json!({"selection":selection,"token":expected,"indexBlobOid":oid,"applied":true}))
        } else {
            let prepared = prepare(&root, &repo, &selection, owner, &workspace.instance_id)?;
            Ok(json!({"selection":selection,"token":prepared.token,
                "removedCount":prepared.block.old.len(),"addedCount":prepared.block.new.len(),
                "choices":prepared.block.choices()?,"candidateSha256":digest(&prepared.candidate)}))
        }
    })
    .await
}

#[cfg(test)]
#[path = "mobile_workspace_git_partial_stage_tests.rs"]
mod tests;
