//! Narrow remote synchronization plans for authenticated clients.
//! Network I/O uses the existing Git executable/credential helpers; a client
//! cannot supply a URL, a refspec, an arbitrary command, or force a push.
use git2::{BranchType, Oid, Repository, RepositoryState, StatusOptions};
use serde::Serialize;
use std::path::Path;

use super::{GitError, GitErrorKind};

const MAX_REMOTE_BRANCHES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncTarget {
    pub remote: String,
    pub branch: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitSyncState {
    pub branch: Option<String>,
    pub head_oid: Option<String>,
    pub upstream: Option<GitSyncTarget>,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    pub clean: bool,
    pub operation_in_progress: bool,
    pub remotes: Vec<String>,
    pub remote_branches: Vec<GitSyncTarget>,
    pub remote_branches_truncated: bool,
}

fn conflict(message: &str) -> GitError {
    GitError::new(GitErrorKind::Conflict, message)
}

fn open_exact(root: &Path) -> Result<Repository, GitError> {
    let repo = Repository::open(root).map_err(GitError::from_git2)?;
    let workdir = repo.workdir().and_then(|path| dunce::canonicalize(path).ok());
    if workdir.as_deref() != dunce::canonicalize(root).ok().as_deref() || workdir.is_none() {
        return Err(conflict("Selected workspace is not the Git worktree root"));
    }
    Ok(repo)
}

fn safe_remote_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.len() <= 255
        && git2::Reference::is_valid_name(&format!("refs/remotes/{name}/branch"))
}
fn safe_branch(name: &str) -> bool {
    !name.is_empty() && name.len() <= 1024
        && git2::Reference::is_valid_name(&format!("refs/heads/{name}"))
}

fn tracking_ref(target: &GitSyncTarget) -> String {
    format!("refs/remotes/{}/{}", target.remote, target.branch)
}

pub fn git_sync_state(root: &Path) -> Result<GitSyncState, GitError> {
    let repo = open_exact(root)?;
    let mut remotes: Vec<String> = repo.remotes().map_err(GitError::from_git2)?
        .iter().filter_map(|entry| entry.ok().flatten()).filter(|name| safe_remote_name(name)).map(str::to_string).collect();
    remotes.sort();
    remotes.dedup();
    let head = repo.head().ok();
    let branch = head.as_ref().filter(|head| head.is_branch())
        .and_then(|head| head.shorthand().ok()).map(str::to_string);
    let head_oid = head.as_ref().and_then(|head| head.target()).map(|id| id.to_string());
    let config = repo.config().map_err(GitError::from_git2)?;
    let upstream = branch.as_ref().and_then(|branch| {
        let remote = config.get_string(&format!("branch.{branch}.remote")).ok()?;
        let merge = config.get_string(&format!("branch.{branch}.merge")).ok()?;
        let dest = merge.strip_prefix("refs/heads/")?;
        if !remotes.contains(&remote) || !safe_branch(dest) { return None; }
        Some(GitSyncTarget { remote, branch: dest.to_owned() })
    });
    let counts = if let (Some(branch), Some(head_oid), Some(_)) = (&branch, &head_oid, &upstream) {
        // Counts and fast-forward pull use the same standard tracking ref.
        let _ = branch;
        repo.find_reference(&tracking_ref(upstream.as_ref().expect("configured upstream"))).ok()
            .and_then(|reference| reference.target())
            .map(|oid| repo.graph_ahead_behind(Oid::from_str(head_oid).expect("valid HEAD"), oid))
            .transpose().map_err(GitError::from_git2)?
    } else { None };
    let mut remote_branches = Vec::new();
    let mut remote_branches_truncated = false;
    for item in repo.branches(Some(BranchType::Remote)).map_err(GitError::from_git2)? {
        let (branch, _) = item.map_err(GitError::from_git2)?;
        if branch.get().symbolic_target().map_err(GitError::from_git2)?.is_some() { continue; }
        let Ok(Some(name)) = branch.name() else { continue; };
        let Some(remote) = remotes.iter().filter(|remote| {
            name.strip_prefix(remote.as_str()).is_some_and(|tail| tail.starts_with('/'))
        }).max_by_key(|remote| remote.len()) else { continue; };
        let dest = &name[remote.len()+1..];
        if !safe_branch(dest) { continue; }
        if remote_branches.len() == MAX_REMOTE_BRANCHES { remote_branches_truncated = true; break; }
        remote_branches.push(GitSyncTarget { remote: remote.clone(), branch: dest.to_owned() });
    }
    remote_branches.sort_by(|a,b| (&a.remote,&a.branch).cmp(&(&b.remote,&b.branch)));
    let mut options = StatusOptions::new();
    options.include_untracked(true).recurse_untracked_dirs(true).include_ignored(false);
    let statuses = repo.statuses(Some(&mut options)).map_err(GitError::from_git2)?;
    let clean = statuses
        .iter()
        .all(|entry| super::status_entry_is_ignored_junction(&repo, &entry));
    Ok(GitSyncState { branch, head_oid, upstream, ahead:counts.map(|c| c.0),
        behind:counts.map(|c| c.1), clean,
        operation_in_progress:repo.state()!=RepositoryState::Clean,
        remotes,remote_branches,remote_branches_truncated })
}

/// Require the observed branch and commit to match immediately before a write.
/// No remote or refspec from the phone is accepted without registry validation.
pub fn verify_git_sync_state(
    root: &Path, branch: Option<&str>, head: Option<&str>, upstream: Option<&GitSyncTarget>,
) -> Result<GitSyncState, GitError> {
    let state = git_sync_state(root)?;
    if state.branch.as_deref()!=branch || state.head_oid.as_deref()!=head
        || state.upstream.as_ref()!=upstream {
        return Err(conflict("Branch, HEAD or upstream changed; refresh before synchronizing"));
    }
    Ok(state)
}

pub fn git_sync_fetch_args(state: &GitSyncState, remote: &str) -> Result<Vec<String>, GitError> {
    if !safe_remote_name(remote) || !state.remotes.iter().any(|name| name==remote) {
        return Err(GitError::new(GitErrorKind::RemoteNotFound,"Select an existing Git remote"));
    }
    // Limit ref updates to this remote's tracking namespace, regardless of
    // custom configured refspecs. Do not fetch tags or recurse into submodules.
    Ok(vec!["-c".into(),"fetch.pruneTags=false".into(),"-c".into(),format!("remote.{remote}.pruneTags=false"),"fetch".into(),"--prune".into(),"--no-tags".into(),
        "--no-recurse-submodules".into(),"--no-write-fetch-head".into(),
        "--refmap=".into(),"--".into(),remote.into(),
        format!("+refs/heads/*:refs/remotes/{remote}/*")])
}

fn require_active_branch(state: &GitSyncState) -> Result<(&str,&str), GitError> {
    if state.operation_in_progress { return Err(conflict("Finish the current Git operation first")); }
    match (state.branch.as_deref(),state.head_oid.as_deref()) {
        (Some(branch),Some(head)) if safe_branch(branch) && Oid::from_str(head).is_ok() => Ok((branch,head)),
        _ => Err(conflict("Select a local branch with an existing commit")),
    }
}

pub fn git_sync_push_args(state: &GitSyncState, target: &GitSyncTarget) -> Result<Vec<String>, GitError> {
    let (branch,head) = require_active_branch(state)?;
    if !safe_branch(&target.branch) || !safe_remote_name(&target.remote)
        || !state.remotes.contains(&target.remote) {
        return Err(conflict("Select a configured remote branch"));
    }
    // With an upstream only that destination is allowed. Publishing an
    // untracked branch uses the same local name on a selected existing remote.
    if state.upstream.as_ref().map_or(target.branch != branch, |upstream| upstream != target) {
        return Err(conflict("Push destination no longer matches the selected branch"));
    }
    Ok(vec!["-c".into(),format!("remote.{}.mirror=false",target.remote),
        "-c".into(),"push.followTags=false".into(),"push".into(),"--no-force".into(),
        "--no-follow-tags".into(),"--recurse-submodules=no".into(),"--".into(),target.remote.clone(),
        format!("{head}:refs/heads/{}",target.branch)])
}

pub fn git_sync_upstream_args(root: &Path, state: &GitSyncState, target: &GitSyncTarget) -> Result<Vec<String>, GitError> {
    let (branch,_) = require_active_branch(state)?;
    if !safe_branch(&target.branch) || !safe_remote_name(&target.remote) || !state.remotes.contains(&target.remote) {
        return Err(conflict("Select a configured remote branch"));
    }
    let repo = open_exact(root)?;
    let reference = tracking_ref(target);
    let tracked = repo.find_reference(&reference).map_err(|_|conflict("Fetch this remote branch first"))?;
    if tracked.symbolic_target().map_err(GitError::from_git2)?.is_some() || tracked.target().is_none() {
        return Err(conflict("Select an actual remote-tracking branch"));
    }
    Ok(vec!["branch".into(),format!("--set-upstream-to={reference}"),"--".into(),branch.into()])
}

pub fn git_sync_pull_args(root: &Path, state: &GitSyncState) -> Result<Vec<String>, GitError> {
    let (_,head) = require_active_branch(state)?;
    if !state.clean { return Err(conflict("Commit or stash local changes before pulling")); }
    let upstream = state.upstream.as_ref().ok_or_else(||conflict("Set a remote upstream before pulling"))?;
    let repo = open_exact(root)?;
    let oid = repo.find_reference(&tracking_ref(upstream)).ok().and_then(|reference| reference.target())
        .ok_or_else(||conflict("Upstream branch not found after fetching"))?;
    let local = Oid::from_str(head).map_err(GitError::from_git2)?;
    // A local-ahead branch is already up to date; a divergent branch must
    // never be merged or rebased implicitly.
    if local != oid && !repo.graph_descendant_of(oid,local).map_err(GitError::from_git2)?
        && !repo.graph_descendant_of(local,oid).map_err(GitError::from_git2)? {
        return Err(conflict("Branches have diverged; fast-forward pull is not possible"));
    }
    Ok(vec!["merge".into(),"--ff-only".into(),"--no-autostash".into(),
        "--no-edit".into(),oid.to_string()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git_cli::git_in_dir;
    use std::fs;

    fn git(root:&Path,args:&[&str]) -> String { git_in_dir(root,args).unwrap() }
    fn run(root:&Path,args:Vec<String>) { git(root,&args.iter().map(String::as_str).collect::<Vec<_>>()); }

    #[test]
    fn sync_round_trip_uses_reviewed_sha_and_preserves_local_work() {
        let remote = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        let peer = tempfile::tempdir().unwrap();
        git(remote.path(),&["init","--bare","--initial-branch=main"]);
        git(local.path(),&["init","--initial-branch=main"]);
        for root in [local.path(),peer.path()] {
            if root==peer.path() { git(root,&["init","--initial-branch=main"]); }
            git(root,&["config","user.name","Fixture"]);
            git(root,&["config","user.email","test@example.invalid"]);
            git(root,&["config","core.autocrlf","false"]);
            git(root,&["config","commit.gpgsign","false"]);
            git(root,&["remote","add","origin",remote.path().to_str().unwrap()]);
        }
        fs::write(local.path().join("tracked.txt"),"initial\n").unwrap();
        git(local.path(),&["add","tracked.txt"]);
        git(local.path(),&["commit","-m","initial"]);
        let initial=git_sync_state(local.path()).unwrap();
        let target=GitSyncTarget{remote:"origin".into(),branch:"main".into()};
        assert!(initial.upstream.is_none());
        assert!(git_sync_fetch_args(&initial,"--all").is_err());
        assert!(git_sync_push_args(&initial,&GitSyncTarget{remote:"origin".into(),branch:"other".into()}).is_err());
        let push=git_sync_push_args(&initial,&target).unwrap();
        assert!(push.last().unwrap().starts_with(initial.head_oid.as_deref().unwrap()));
        run(local.path(),push);
        run(local.path(),git_sync_fetch_args(&initial,"origin").unwrap());
        run(local.path(),git_sync_upstream_args(local.path(),&initial,&target).unwrap());
        let synced=git_sync_state(local.path()).unwrap();
        assert_eq!(synced.upstream.as_ref(),Some(&target));
        assert_eq!((synced.ahead,synced.behind),(Some(0),Some(0)));
        assert!(verify_git_sync_state(local.path(),initial.branch.as_deref(),initial.head_oid.as_deref(),None).is_err());
        run(peer.path(),git_sync_fetch_args(&git_sync_state(peer.path()).unwrap(),"origin").unwrap());
        git(peer.path(),&["checkout","-B","main","origin/main"]);
        fs::write(peer.path().join("tracked.txt"),"remote edit\n").unwrap();
        git(peer.path(),&["commit","-am","remote edit"]);
        let peer_state=git_sync_state(peer.path()).unwrap();
        run(peer.path(),git_sync_push_args(&peer_state,&target).unwrap());
        run(local.path(),git_sync_fetch_args(&synced,"origin").unwrap());
        let behind=git_sync_state(local.path()).unwrap();
        assert_eq!(behind.behind,Some(1));
        fs::write(local.path().join("tracked.txt"),"local edit\n").unwrap();
        assert!(git_sync_pull_args(local.path(),&git_sync_state(local.path()).unwrap()).is_err());
        assert_eq!(fs::read_to_string(local.path().join("tracked.txt")).unwrap(),"local edit\n");
        git(local.path(),&["restore","tracked.txt"]);
        run(local.path(),git_sync_pull_args(local.path(),&git_sync_state(local.path()).unwrap()).unwrap());
        let current=git_sync_state(local.path()).unwrap();
        assert_eq!(current.head_oid,peer_state.head_oid);
        assert_eq!(current.behind,Some(0));
        assert_eq!(fs::read_to_string(local.path().join("tracked.txt")).unwrap(),"remote edit\n");

        fs::write(local.path().join("tracked.txt"),"local commit\n").unwrap();
        git(local.path(),&["commit","-am","local commit"]);
        fs::write(peer.path().join("tracked.txt"),"peer commit\n").unwrap();
        git(peer.path(),&["commit","-am","peer commit"]);
        run(peer.path(),git_sync_push_args(&git_sync_state(peer.path()).unwrap(),&target).unwrap());
        run(local.path(),git_sync_fetch_args(&git_sync_state(local.path()).unwrap(),"origin").unwrap());
        let divergent=git_sync_state(local.path()).unwrap();
        assert_eq!((divergent.ahead,divergent.behind),(Some(1),Some(1)));
        assert!(git_sync_pull_args(local.path(),&divergent).is_err());
        let push=git_sync_push_args(&divergent,&target).unwrap();
        assert!(git_in_dir(local.path(),&push.iter().map(String::as_str).collect::<Vec<_>>()).is_err());
        assert_eq!(git_sync_state(local.path()).unwrap().head_oid,divergent.head_oid);
        assert_eq!(fs::read_to_string(local.path().join("tracked.txt")).unwrap(),"local commit\n");
    }
}
