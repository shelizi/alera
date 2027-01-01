//! Working-tree Reading Diff snapshots. Index and HEAD are immutable blob
//! sources; live text is read only via the pinned, no-follow workspace root.
//! Never print libgit2's live workdir diff or invoke Git filters/hooks.
use super::*;
use alera_core::git_diff_mode::worktree_file_mode;
use alera_core::workspace_files::read_workspace_text_snapshot_from_root;

const MAX_LIVE_FILE_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum WorkingArea {
    All,
    Staged,
    Unstaged,
    Untracked,
}

impl WorkingArea {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Staged => "staged",
            Self::Unstaged => "unstaged",
            Self::Untracked => "untracked",
        }
    }
}

pub(super) struct Snapshot {
    pub area: WorkingArea,
    pub bytes: Vec<u8>,
    pub files: usize,
}

fn unavailable() -> HostError {
    HostError::state("Working-tree Reading Diff cannot capture this complete text snapshot. Select a smaller regular text file or resolve unsupported changes.")
}

fn git_error(_: git2::Error) -> HostError {
    HostError::state("Working-tree Git snapshot unavailable; refresh the changes and retry.")
}

fn append(output: &mut Vec<u8>, value: &[u8], limit: usize) -> HostResult<()> {
    if output.len().saturating_add(value.len()) > limit {
        return Err(HostError::state(
            "Working-tree comparison exceeds 4 MiB; select individual files.",
        ));
    }
    output.extend_from_slice(value);
    Ok(())
}

fn quote_path(prefix: &str, path: &str) -> String {
    let value = format!("{prefix}{path}");
    if value
        .bytes()
        .all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\'))
    {
        return value;
    }
    let mut result = String::from("\"");
    for byte in value.bytes() {
        match byte {
            b'"' | b'\\' => {
                result.push('\\');
                result.push(char::from(byte));
            }
            32..=126 => result.push(char::from(byte)),
            _ => result.push_str(&format!("\\{byte:03o}")),
        }
    }
    result.push('"');
    result
}

fn text_patch(
    path: &str,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
    mode: u32,
) -> HostResult<Vec<u8>> {
    if before.is_none() && after.is_none() {
        return Err(unavailable());
    }
    let a = quote_path("a/", path);
    let b = quote_path("b/", path);
    let mut header = format!("diff --git {a} {b}\n");
    if before.is_none() {
        header.push_str(&format!("new file mode {mode:06o}\n"));
    } else if after.is_none() {
        header.push_str(&format!("deleted file mode {mode:06o}\n"));
    }
    let old = before.unwrap_or_default();
    let new = after.unwrap_or_default();
    if old == new {
        // Empty additions/deletions still have a real structural change.
        // A mode-only or filtered tracked change is not a text snapshot.
        if before.is_some() && after.is_some() {
            return Err(unavailable());
        }
        return Ok(header.into_bytes());
    }
    let mut options = DiffOptions::new();
    options.force_text(true);
    let mut patch =
        git2::Patch::from_buffers(old, None, new, None, Some(&mut options)).map_err(git_error)?;
    let buffer = patch.to_buf().map_err(git_error)?;
    // Use only hunks produced by libgit2 from the safe byte buffers. The
    // file headers describe actual presence, not two synthetic buffers.
    let bytes: &[u8] = buffer.as_ref();
    let start = bytes
        .windows(3)
        .enumerate()
        .find(|(index, chunk)| *chunk == b"@@ " && (*index == 0 || bytes[*index - 1] == b'\n'))
        .map(|(index, _)| index)
        .ok_or_else(unavailable)?;
    header.push_str(&format!(
        "--- {}\n+++ {}\n",
        if before.is_some() {
            a.as_str()
        } else {
            "/dev/null"
        },
        if after.is_some() {
            b.as_str()
        } else {
            "/dev/null"
        }
    ));
    let mut result = header.into_bytes();
    append(&mut result, &bytes[start..], MAX_COMMITTED_DIFF_BYTES)?;
    Ok(result)
}

fn regular_mode(mode: u32) -> bool {
    matches!(mode, 0o100644 | 0o100755)
}

fn old_text(repo: &Repository, index: &Index, path: &str) -> HostResult<(Vec<u8>, u32)> {
    let entry = index.get_path(Path::new(path), 0).ok_or_else(unavailable)?;
    if !regular_mode(entry.mode) {
        return Err(unavailable());
    }
    let (size, kind) = repo
        .odb()
        .map_err(git_error)?
        .read_header(entry.id)
        .map_err(git_error)?;
    if kind != git2::ObjectType::Blob || size as u64 > MAX_LIVE_FILE_BYTES {
        return Err(unavailable());
    }
    let blob = repo.find_blob(entry.id).map_err(git_error)?;
    let bytes = blob.content();
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        return Err(unavailable());
    }
    Ok((bytes.to_vec(), entry.mode))
}

fn live_text(root: &WorkspaceFileRoot, path: &str) -> HostResult<Vec<u8>> {
    // The existing reader checks metadata before/after reading, refuses
    // symlinks/reparse traversal and limits one regular UTF-8 file to 512 KiB.
    read_workspace_text_snapshot_from_root(root, path, MAX_LIVE_FILE_BYTES)
        .map_err(|_| unavailable())?
        .map(String::into_bytes)
        .ok_or_else(unavailable)
}

fn checked_path(root: &Path, registered: &[PathBuf], path: &Path) -> HostResult<String> {
    if !path_allowed(root, registered, path) {
        return Err(unavailable());
    }
    path.to_str().map(str::to_owned).ok_or_else(unavailable)
}

fn staged(
    repo: &Repository,
    index: &Index,
    root: &Path,
    registered: &[PathBuf],
    selected: Option<&str>,
    limit: usize,
    max_files: usize,
) -> HostResult<Snapshot> {
    let tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree().map_err(git_error)?),
        Err(error) if error.code() == git2::ErrorCode::UnbornBranch => None,
        Err(error) => return Err(git_error(error)),
    };
    let mut options = DiffOptions::new();
    if let Some(path) = selected {
        options.pathspec(path).disable_pathspec_match(true);
    }
    let diff = repo
        .diff_tree_to_index(tree.as_ref(), Some(index), Some(&mut options))
        .map_err(git_error)?;
    let include = |delta: &git2::DiffDelta<'_>| {
        selected.is_none_or(|p| {
            delta.old_file().path() == Some(Path::new(p))
                || delta.new_file().path() == Some(Path::new(p))
        })
    };
    let mut files = 0;
    for delta in diff.deltas().filter(&include) {
        files += 1;
        if files > max_files {
            return Err(unavailable());
        }
        for file in [delta.old_file(), delta.new_file()] {
            if let Some(path) = file.path() {
                checked_path(root, registered, path)?;
            }
            if file.exists()
                && !matches!(
                    file.mode(),
                    git2::FileMode::Blob | git2::FileMode::BlobExecutable
                )
            {
                return Err(unavailable());
            }
        }
    }
    let (bytes, truncated) =
        mobile_workspace_git_patch_budget::print(&diff, limit, include).map_err(git_error)?;
    if truncated {
        return Err(unavailable());
    }
    if files != 0 && bytes.is_empty() {
        return Err(unavailable());
    }
    Ok(Snapshot {
        area: WorkingArea::Staged,
        bytes,
        files,
    })
}

fn workdir(
    repo: &Repository,
    index: &Index,
    root: &WorkspaceFileRoot,
    registered: &[PathBuf],
    selected: Option<&str>,
    area: WorkingArea,
    limit: usize,
    max_files: usize,
) -> HostResult<Snapshot> {
    let mut options = DiffOptions::new();
    if let Some(path) = selected {
        options.pathspec(path).disable_pathspec_match(true);
    }
    options.include_typechange(true);
    if area == WorkingArea::Untracked {
        options.include_untracked(true).recurse_untracked_dirs(true);
    }
    // The workdir delta list provides identities/status only, never the
    // source sent to AI. All live contents come from the pinned reader.
    let diff = repo
        .diff_index_to_workdir(Some(index), Some(&mut options))
        .map_err(git_error)?;
    let mut output = Vec::new();
    let mut files = 0;
    for delta in diff.deltas() {
        let status = delta.status();
        if area == WorkingArea::Untracked && status != Delta::Untracked {
            continue;
        }
        if area == WorkingArea::Unstaged && status == Delta::Untracked {
            continue;
        }
        let path = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .ok_or_else(unavailable)?;
        if selected.is_some_and(|p| path != Path::new(p)) {
            continue;
        }
        let path = checked_path(root.canonical_path(), registered, path)?;
        files += 1;
        if files > max_files {
            return Err(unavailable());
        }
        let bytes = match (area, status) {
            (WorkingArea::Untracked, Delta::Untracked) => {
                if !matches!(
                    worktree_file_mode(&delta.new_file(), repo.workdir()),
                    git2::FileMode::Blob | git2::FileMode::BlobExecutable
                ) {
                    return Err(unavailable());
                }
                let mode = if worktree_file_mode(&delta.new_file(), repo.workdir())
                    == git2::FileMode::BlobExecutable
                {
                    0o100755
                } else {
                    0o100644
                };
                text_patch(&path, None, Some(&live_text(root, &path)?), mode)?
            }
            (WorkingArea::Unstaged, Delta::Modified) => {
                let (before, mode) = old_text(repo, index, &path)?;
                if !matches!(
                    worktree_file_mode(&delta.new_file(), repo.workdir()),
                    git2::FileMode::Blob | git2::FileMode::BlobExecutable
                ) {
                    return Err(unavailable());
                }
                // Mode-only or combined mode+text changes need a distinct
                // metadata review; do not silently describe them as text only.
                if (mode == 0o100755)
                    != (worktree_file_mode(&delta.new_file(), repo.workdir())
                        == git2::FileMode::BlobExecutable)
                {
                    return Err(unavailable());
                }
                text_patch(&path, Some(&before), Some(&live_text(root, &path)?), mode)?
            }
            (WorkingArea::Unstaged, Delta::Deleted) => {
                let (before, mode) = old_text(repo, index, &path)?;
                // A deletion uses the index blob only; it must not follow a
                // replaced live path or guess at a concurrent recreation.
                if !std::fs::symlink_metadata(root.canonical_path().join(&path))
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                {
                    return Err(unavailable());
                }
                text_patch(&path, Some(&before), None, mode)?
            }
            _ => return Err(unavailable()),
        };
        append(&mut output, &bytes, limit)?;
    }
    Ok(Snapshot {
        area,
        bytes: output,
        files,
    })
}

pub(super) fn snapshots(
    root: &Path,
    registered: &[PathBuf],
    selected: Option<&str>,
    area: WorkingArea,
) -> HostResult<Vec<Snapshot>> {
    let pinned = open_workspace_file_root(root.to_str().ok_or_else(unavailable)?)
        .map_err(|_| unavailable())?;
    if pinned.canonical_path() != root {
        return Err(unavailable());
    }
    let repo = open_mobile_git_repository(root)?;
    let mut index = repo.index().map_err(git_error)?;
    index.read(true).map_err(git_error)?;
    if index.has_conflicts() {
        return Err(HostError::state(
            "Resolve Git index conflicts before preparing a working-tree Reading Diff.",
        ));
    }
    if let Some(path) = selected {
        checked_path(root, registered, Path::new(path))?;
    }
    let areas = match area {
        WorkingArea::All => vec![
            WorkingArea::Staged,
            WorkingArea::Unstaged,
            WorkingArea::Untracked,
        ],
        other => vec![other],
    };
    let mut result = Vec::new();
    let (mut total_bytes, mut total_files, mut total_rows) = (0usize, 0usize, 0usize);
    for area in areas {
        let limit = MAX_COMMITTED_DIFF_BYTES - total_bytes;
        let max_files = MAX_FILES - total_files;
        let section = match area {
            WorkingArea::Staged => {
                staged(&repo, &index, root, registered, selected, limit, max_files)?
            }
            WorkingArea::Unstaged | WorkingArea::Untracked => workdir(
                &repo, &index, &pinned, registered, selected, area, limit, max_files,
            )?,
            WorkingArea::All => unreachable!(),
        };
        if section.files > 0 {
            total_rows += section.bytes.iter().filter(|&&byte| byte == b'\n').count()
                + usize::from(!section.bytes.ends_with(b"\n"));
            if total_rows > 100_000 {
                return Err(HostError::state(
                    "Working-tree comparison exceeds 100,000 diff rows; select a smaller scope.",
                ));
            }
            total_files += section.files;
            total_bytes += section.bytes.len();
            result.push(section);
        }
    }
    if result.is_empty() {
        return Err(HostError::state(
            "No matching working-tree changes are available to review.",
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn working_tree_ai_review_rejects_binary_oversized_and_unregistered_content() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        Repository::init(&root).unwrap();
        std::fs::write(root.join("binary.dat"), [0, 1, 2]).unwrap();
        std::fs::write(
            root.join("large.txt"),
            vec![b'a'; MAX_LIVE_FILE_BYTES as usize + 1],
        )
        .unwrap();
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join("nested/a.rs"), "nested\n").unwrap();
        assert!(snapshots(&root, &[], Some("binary.dat"), WorkingArea::Untracked).is_err());
        assert!(snapshots(&root, &[], Some("large.txt"), WorkingArea::Untracked).is_err());
        assert!(snapshots(
            &root,
            &[root.join("nested")],
            Some("nested/a.rs"),
            WorkingArea::Untracked
        )
        .is_err());
        assert!(snapshots(&root, &[], Some(".git/config"), WorkingArea::Untracked).is_err());
    }
    #[test]
    fn working_tree_ai_review_snapshots_separate_areas_without_mutating_index() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let repo = Repository::init(&root).unwrap();
        std::fs::write(root.join("main.rs"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("main.rs")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        std::fs::write(root.join("main.rs"), "staged\n").unwrap();
        index.add_path(Path::new("main.rs")).unwrap();
        index.write().unwrap();
        let oid = index.get_path(Path::new("main.rs"), 0).unwrap().id;
        std::fs::write(root.join("main.rs"), "unstaged\n").unwrap();
        std::fs::write(root.join("fresh file.rs"), "untracked\n").unwrap();
        std::fs::write(root.join(".gitignore"), "secret.tmp\n").unwrap();
        std::fs::write(root.join("secret.tmp"), "IGNORED_SECRET").unwrap();
        let result = snapshots(&root, &[], None, WorkingArea::All).unwrap();
        assert_eq!(
            result.iter().map(|s| s.area).collect::<Vec<_>>(),
            [
                WorkingArea::Staged,
                WorkingArea::Unstaged,
                WorkingArea::Untracked
            ]
        );
        let staged = String::from_utf8_lossy(&result[0].bytes);
        assert!(
            staged.contains("-base") && staged.contains("+staged") && !staged.contains("unstaged")
        );
        let unstaged = String::from_utf8_lossy(&result[1].bytes);
        assert!(
            unstaged.contains("-staged")
                && unstaged.contains("+unstaged")
                && !unstaged.contains("-base")
        );
        let untracked = String::from_utf8_lossy(&result[2].bytes);
        assert!(untracked.contains("+untracked") && !untracked.contains("IGNORED_SECRET"));
        for section in result {
            prepare_committed_review(section.bytes, ReviewKind::ReadingDiff, 65536, "").unwrap();
        }
        assert_eq!(
            repo.index()
                .unwrap()
                .get_path(Path::new("main.rs"), 0)
                .unwrap()
                .id,
            oid
        );
        assert_eq!(
            std::fs::read_to_string(root.join("main.rs")).unwrap(),
            "unstaged\n"
        );
        let single = snapshots(&root, &[], Some("fresh file.rs"), WorkingArea::Untracked).unwrap();
        assert_eq!(single[0].files, 1);
        assert!(snapshots(&root, &[], Some("secret.tmp"), WorkingArea::Untracked).is_err());
        assert!(snapshots(
            &root,
            &[root.join("fresh file.rs")],
            Some("fresh file.rs"),
            WorkingArea::Untracked
        )
        .is_err());
    }
    #[test]
    fn working_tree_ai_review_handles_deleted_and_empty_added_files() {
        let deleted = text_patch("folder/a.rs", Some(b"old\n"), None, 0o100644).unwrap();
        let added = text_patch("folder/b.rs", None, Some(b"new"), 0o100644).unwrap();
        let empty = text_patch("folder/empty.rs", None, Some(b""), 0o100644).unwrap();
        let joined = [deleted, added, empty].concat();
        let anchors = alera_core::reading_diff::committed_review::changed_anchors(&joined).unwrap();
        assert_eq!(anchors.len(), 2);
        assert!(anchors
            .values()
            .any(|a| a.path == "folder/a.rs" && a.evidence == "old"));
        assert!(anchors
            .values()
            .any(|a| a.path == "folder/b.rs" && a.evidence == "new"));
        assert!(text_patch("same", Some(b"x"), Some(b"x"), 0o100644).is_err());
    }
}
