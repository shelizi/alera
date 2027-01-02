use git2::{Oid, Repository, Tree};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

pub(super) fn ensure_checkout_paths_do_not_traverse_links(
    repo: &Repository,
    head_tree: &Tree<'_>,
    merged_tree_id: Oid,
) -> Result<usize, String> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| "The integration repository has no worktree.".to_owned())?;
    let merged_tree = repo.find_tree(merged_tree_id).map_err(super::git_problem)?;
    let diff = repo
        .diff_tree_to_tree(Some(head_tree), Some(&merged_tree), None)
        .map_err(super::git_problem)?;
    for delta in diff.deltas() {
        for file in [delta.old_file(), delta.new_file()] {
            let Some(bytes) = file.path_bytes() else {
                continue;
            };
            let shown_path = String::from_utf8_lossy(bytes);
            let relative_path = std::str::from_utf8(bytes)
                .map_err(|_| format!("The merge path {shown_path:?} cannot be checked safely."))?;
            let relative = Path::new(relative_path);
            if relative.as_os_str().is_empty()
                || relative
                    .components()
                    .any(|component| !matches!(component, Component::Normal(_)))
            {
                return Err(format!(
                    "The merge path {shown_path:?} is not a safe worktree path."
                ));
            }
            if let Some(link) = first_link_component(workdir, relative)? {
                let link_path = if link == workdir {
                    "<worktree root>".to_owned()
                } else {
                    link.strip_prefix(workdir)
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|_| "<worktree root>".to_owned())
                };
                return Err(format!(
                    "The merge would write through link {link_path:?} while updating {relative_path:?}. Remove the link or choose another integration worktree."
                ));
            }
        }
    }
    Ok(diff.deltas().len())
}

fn first_link_component(root: &Path, relative: &Path) -> Result<Option<PathBuf>, String> {
    let root_metadata = fs::symlink_metadata(root)
        .map_err(|error| format!("The integration worktree could not be inspected: {error}"))?;
    if alera_core::git::is_filesystem_link(root, &root_metadata)
        .map_err(|error| format!("The integration worktree link could not be inspected: {error}"))?
    {
        return Ok(Some(root.to_path_buf()));
    }
    let mut path = root.to_path_buf();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        path.push(component.as_os_str());
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(format!(
                    "The merge path {:?} could not be inspected: {error}",
                    relative.display()
                ));
            }
        };
        if alera_core::git::is_filesystem_link(&path, &metadata).map_err(|error| {
            format!(
                "The merge path {:?} link could not be inspected: {error}",
                relative.display()
            )
        })? {
            return Ok(Some(path));
        }
        if components.peek().is_some() && !metadata.is_dir() {
            return Ok(None);
        }
    }
    Ok(None)
}
