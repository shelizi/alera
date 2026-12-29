//! What the branch of a worktree is compared with when a person looks at its
//! changes. The name of the main branch is never assumed.
use super::{open_repo, GitError};
use git2::{Oid, Repository};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewBase {
    /// As Git names it, such as `main` or `origin/develop`.
    pub name: String,
    /// Where the branch began. The comparison starts there, so what others
    /// added to the base meanwhile does not show as removed.
    pub merge_base: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReviewPlace {
    /// None while no branch is checked out.
    pub branch: Option<String>,
    /// None before the first commit.
    pub head: Option<String>,
    pub base: Option<ReviewBase>,
    /// The worktree is on the base branch itself.
    pub on_base: bool,
}

/// `source` is the branch the worktree was made from, which counts only when
/// the repository does not tell its main branch.
pub fn review_place(path: &str, source: Option<&str>) -> Result<ReviewPlace, GitError> {
    let repo = open_repo(path)?;
    let mut place = ReviewPlace::default();
    let Ok(head) = repo.head() else {
        return Ok(place);
    };
    place.branch = head
        .is_branch()
        .then(|| head.shorthand().ok().map(str::to_owned))
        .flatten();
    let Ok(commit) = head.peel_to_commit() else {
        return Ok(place);
    };
    place.head = Some(commit.id().to_string());
    let Some(name) = main_branch(&repo, source) else {
        return Ok(place);
    };
    place.on_base = place.branch.as_deref() == Some(name.as_str());
    if !place.on_base {
        place.base = nearest(&repo, commit.id(), &name);
    }
    Ok(place)
}

/// Without the name of a remote.
fn main_branch(repo: &Repository, source: Option<&str>) -> Option<String> {
    let remotes = remote_names(repo);
    let of_remote = remotes.iter().find_map(|remote| {
        let head = repo.find_reference(&format!("refs/remotes/{remote}/HEAD"));
        let head = head.ok()?;
        let target = head.symbolic_target().ok()??;
        let name = target.strip_prefix(&format!("refs/remotes/{remote}/"))?;
        exists(repo, name).then(|| name.to_owned())
    });
    let common = || {
        ["main", "master"]
            .into_iter()
            .find(|name| exists(repo, name))
            .map(str::to_owned)
    };
    let source = || {
        let source = source?.trim();
        let short = remotes
            .iter()
            .find_map(|remote| source.strip_prefix(&format!("{remote}/")))
            .unwrap_or(source);
        (!short.is_empty() && exists(repo, short)).then(|| short.to_owned())
    };
    // The folder the repository was cloned to usually stays on it.
    let first_folder = || {
        let first = Repository::open(repo.commondir()).ok()?;
        let head = first.head().ok()?;
        let name = head.is_branch().then(|| head.shorthand().ok())??;
        Some(name.to_owned())
    };
    of_remote
        .or_else(common)
        .or_else(source)
        .or_else(first_folder)
}

/// `origin` before the others.
fn remote_names(repo: &Repository) -> Vec<String> {
    let mut names: Vec<String> = repo
        .remotes()
        .map(|all| {
            all.iter()
                .filter_map(|name| name.ok().flatten().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|name| name != "origin");
    names
}

fn candidates(repo: &Repository, name: &str) -> Vec<(String, Oid)> {
    let remote = remote_names(repo).into_iter().map(|remote| {
        (
            format!("{remote}/{name}"),
            format!("refs/remotes/{remote}/{name}"),
        )
    });
    std::iter::once((name.to_owned(), format!("refs/heads/{name}")))
        .chain(remote)
        .filter_map(|(shown, full)| {
            let commit = repo.find_reference(&full).ok()?.peel_to_commit().ok()?;
            Some((shown, commit.id()))
        })
        .collect()
}

fn exists(repo: &Repository, name: &str) -> bool {
    !candidates(repo, name).is_empty()
}

/// A local copy may be behind its remote, or ahead of it. The one the branch
/// left last shows only what belongs to the branch.
fn nearest(repo: &Repository, head: Oid, name: &str) -> Option<ReviewBase> {
    let mut best: Option<(String, Oid)> = None;
    for (shown, commit) in candidates(repo, name) {
        let Ok(met) = repo.merge_base(commit, head) else {
            continue;
        };
        let nearer = match &best {
            None => true,
            Some((_, known)) => repo.graph_descendant_of(met, *known).unwrap_or(false),
        };
        if nearer {
            best = Some((shown, met));
        }
    }
    best.map(|(name, met)| ReviewBase {
        name,
        merge_base: met.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::GitErrorKind;
    use git2::{RepositoryInitOptions, Signature};
    use std::path::Path;

    fn repository(branch: &str) -> (tempfile::TempDir, Repository) {
        let folder = tempfile::tempdir().unwrap();
        let mut options = RepositoryInitOptions::new();
        options.initial_head(branch);
        let repo = Repository::init_opts(folder.path(), &options).unwrap();
        (folder, repo)
    }

    fn commit(repo: &Repository, name: &str) -> Oid {
        std::fs::write(repo.workdir().unwrap().join(name), name).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(name)).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let who = Signature::now("A", "a@example.com").unwrap();
        let parent = repo.head().ok().and_then(|head| head.peel_to_commit().ok());
        let parents: Vec<_> = parent.iter().collect();
        repo.commit(Some("HEAD"), &who, &who, name, &tree, &parents)
            .unwrap()
    }

    fn switch(repo: &Repository, name: &str) {
        let at = repo.head().unwrap().peel_to_commit().unwrap();
        repo.branch(name, &at, false).unwrap();
        repo.set_head(&format!("refs/heads/{name}")).unwrap();
    }

    fn place(folder: &tempfile::TempDir, source: Option<&str>) -> ReviewPlace {
        review_place(folder.path().to_str().unwrap(), source).unwrap()
    }

    #[test]
    fn a_branch_is_compared_with_where_it_left_the_main_branch() {
        let (folder, repo) = repository("main");
        let left = commit(&repo, "one");
        switch(&repo, "work");
        let head = commit(&repo, "two");
        let found = place(&folder, Some("elsewhere"));
        assert_eq!(found.branch.as_deref(), Some("work"));
        assert_eq!(found.head, Some(head.to_string()));
        assert!(!found.on_base);
        let base = found.base.unwrap();
        assert_eq!(
            (base.name.as_str(), base.merge_base),
            ("main", left.to_string())
        );
    }

    #[test]
    fn the_remote_tells_the_main_branch_and_the_nearer_copy_counts() {
        let (folder, repo) = repository("main");
        let first = commit(&repo, "one");
        repo.remote("origin", "https://example.com/a.git").unwrap();
        switch(&repo, "develop");
        let shared = commit(&repo, "two");
        repo.reference("refs/remotes/origin/develop", shared, true, "")
            .unwrap();
        let head = "refs/remotes/origin/HEAD";
        repo.reference_symbolic(head, "refs/remotes/origin/develop", true, "")
            .unwrap();
        switch(&repo, "work");
        commit(&repo, "three");
        // The copy on this computer was not updated for a while.
        repo.reference("refs/heads/develop", first, true, "")
            .unwrap();
        let base = place(&folder, None).base.unwrap();
        assert_eq!(
            (base.name.as_str(), base.merge_base),
            ("origin/develop", shared.to_string())
        );
        // Or it has more than the remote.
        repo.reference("refs/heads/develop", shared, true, "")
            .unwrap();
        repo.reference("refs/remotes/origin/develop", first, true, "")
            .unwrap();
        assert_eq!(place(&folder, None).base.unwrap().name, "develop");
    }

    #[test]
    fn another_name_is_taken_from_where_the_worktree_was_made() {
        let (folder, repo) = repository("trunk");
        commit(&repo, "one");
        assert!(place(&folder, None).on_base);
        switch(&repo, "work");
        assert_eq!(place(&folder, Some("trunk")).base.unwrap().name, "trunk");
    }

    #[test]
    fn a_repository_without_a_commit_and_a_plain_folder_are_told_apart() {
        let (folder, _repo) = repository("main");
        assert_eq!(place(&folder, None), ReviewPlace::default());
        let plain = tempfile::tempdir().unwrap();
        let error = review_place(plain.path().to_str().unwrap(), None).unwrap_err();
        assert_eq!(error.kind, GitErrorKind::NotARepository);
    }
}
