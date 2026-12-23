import 'dart:typed_data';

import 'package:alera/src/shared/infra/git/git_worktree_entry.dart';
import 'package:alera/src/shared/infra/git/git_commit_ops_models.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_explorer_status.dart';
import 'package:alera/src/shared/infra/git/git_remote.dart';
import 'package:alera/src/shared/infra/git/git_query_ports.dart';
import 'package:alera/src/shared/infra/git/git_repository_probe_port.dart';
import 'package:alera/src/shared/infra/git/git_hosted_review_retention_port.dart';
import 'package:alera/src/shared/infra/git/git_source_control_query_port.dart';
import 'package:alera/src/shared/infra/git/git_index_mutation_port.dart';
import 'package:alera/src/shared/infra/git/git_working_tree_diff_query_port.dart';
import 'package:alera/src/shared/infra/git/git_diff_blob_query_port.dart';
import 'package:alera/src/shared/infra/git/git_file_revision_query_port.dart';
import 'package:alera/src/shared/infra/git/git_merge_conflict_port.dart';

/// Injectable boundary for git operations. Mirrors the raw git plumbing only;
/// orchestration (paths, slugs, persistence, reconciliation) lives in the
/// feature services that depend on this.
///
/// Methods complete normally on success and throw a `GitException` subtype on
/// failure. The production implementation (`RustGitBackend`) is backed by Rust
/// (libgit2 for local operations, the `git` CLI for clone) through
/// flutter_rust_bridge; tests use an in-memory fake.
abstract interface class GitBackend
    implements
        GitHistoryQueryPort,
        GitCommitCompareQueryPort,
        GitRepositoryProbePort,
        GitHostedReviewRetentionPort,
        GitSourceControlQueryPort,
        GitIndexMutationPort,
        GitWorkingTreeDiffQueryPort,
        GitDiffBlobQueryPort,
        GitFileRevisionQueryPort,
        GitMergeConflictPort {
  /// Whether [path] resolves to a git repository work tree.
  @override
  Future<bool> isGitRepository(String path);

  /// The absolute work-tree root containing [path], or null when [path] is not
  /// inside a Git work tree.
  Future<String?> repositoryRoot(String path);

  /// Local and remote-tracking branch short names, sorted and de-duplicated.
  Future<List<String>> listBranches(String path);

  /// The current branch short name, or `HEAD` when detached.
  Future<String> currentBranch(String path);

  /// Creates [branch] at the current HEAD and makes it the active branch for
  /// this checkout without changing the index or working tree.
  Future<void> createAndCheckoutBranch({
    required String path,
    required String branch,
  });

  /// Makes an existing local [branch] active for the checkout at [path].
  /// Implementations must reject unsafe switches rather than discarding local
  /// changes or stealing a branch that belongs to another worktree.
  Future<void> checkoutBranch({required String path, required String branch});

  /// Whether a local branch named [branch] exists in [repoPath].
  Future<bool> branchExists(String repoPath, String branch);

  /// Whether [descendantRef] contains [ancestorRef] in its commit ancestry.
  /// Both refs may be local branches, remote-tracking branches, tags, or OIDs.
  Future<bool> isAncestor({
    required String path,
    required String ancestorRef,
    required String descendantRef,
  });

  /// Whether [name] is a valid git branch name.
  Future<bool> isValidBranchName(String name);

  /// Adds a linked worktree at [path] for [targetBranch]. By default the target
  /// branch is created from [sourceBranch]; when [reuseExistingBranch] is true
  /// the target must already exist locally.
  Future<void> createWorktree({
    required String repoPath,
    required String targetBranch,
    required String path,
    required String sourceBranch,
    bool reuseExistingBranch = false,
  });

  /// Refreshes [sourceBranch] before it is used as a linked-workspace source.
  Future<void> refreshSourceBranch({
    required String repoPath,
    required String sourceBranch,
  });

  /// Removes the worktree whose checkout lives at [path], deleting its working
  /// tree files when [force] is set.
  Future<void> removeWorktree({
    required String repoPath,
    required String path,
    bool force = true,
  });

  /// Deletes the local branch [branch].
  Future<void> deleteBranch({
    required String repoPath,
    required String branch,
    bool force = true,
  });

  /// The main work tree plus every linked worktree, with each entry's branch.
  Future<List<GitWorktreeEntry>> listWorktrees(String repoPath);

  /// The repository's configured remotes with their fetch URLs. Used to detect
  /// the git hosting provider (GitHub, Azure DevOps, ...) from the remote
  /// identity of the repository containing [path].
  Future<List<GitRemote>> listRemotes(String path);

  /// Clones [url] into [destinationPath] using the system `git` CLI so the
  /// user's credential helper authenticates private remotes.
  Future<void> clone({required String url, required String destinationPath});

  /// Lists changed files in the working tree split by Git area.
  @override
  Future<GitStatusResult> status(String path);

  /// Compact file and ancestor status projection for the workspace explorer.
  Future<GitExplorerStatusSnapshot> explorerStatusSnapshot(String path);

  /// Lists changed entries for a single workspace-relative file.
  Future<GitStatusResult> statusForPath({
    required String path,
    required String filePath,
  });

  /// Loads one level of read-only changes from a configured submodule.
  Future<GitStatusResult> submoduleStatus({
    required String path,
    required String submodulePath,
    required GitChangeArea area,
  });

  /// Loads a read-only diff for [filePath] in [area].
  @override
  Future<GitDiffResult> diff({
    required String path,
    required String filePath,
    required GitChangeArea area,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  });

  /// Loads a combined read-only diff for all changed files, or a single file
  /// when [filePath] is provided.
  @override
  Future<GitDiffResult> diffAll({
    required String path,
    String? filePath,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  });

  /// Loads one bounded page of a combined working-tree diff. [filePaths] is
  /// the current page from a stable snapshot returned by [status].
  @override
  Future<GitDiffPage> diffAllPage({
    required String path,
    required List<String> filePaths,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  });

  /// Resolves the most recent commit on [gitRef] that established the current
  /// blob version of [filePath]. Returns null when the file does not exist on
  /// that ref.
  @override
  Future<GitFileRevision?> latestFileRevision({
    required String path,
    required String filePath,
    required String gitRef,
  });

  /// Compares the worktree copy of [filePath] against the file stored in
  /// [revisionOid]. The checkout and selected branch are never changed.
  Future<GitDiffResult> fileRevisionDiff({
    required String path,
    required String filePath,
    required String revisionOid,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  });

  /// Raw bytes for a file-revision comparison. [oldSide] reads the file from
  /// [revisionOid]; the new side reads the current working-tree file.
  @override
  Future<Uint8List?> fileRevisionBlobBytes({
    required String path,
    required String filePath,
    required String revisionOid,
    required bool oldSide,
  });

  /// Immutable unified patch used as the source for a reading diff. Passing a
  /// commit selects a commit diff; [area] selects one worktree area; omitting
  /// both combines the visible working-tree changes.
  Future<Uint8List> readingDiffPatch({
    required String path,
    String? filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    String? baseRef,
  });

  /// Raw bytes of one side of a diffed file for binary previews (images).
  /// Pass [area] for worktree diffs or [commitOid]/[parentOid] for commit
  /// diffs. Returns null when that side does not exist (added or deleted
  /// files) or exceeds the preview size cap.
  @override
  Future<Uint8List?> diffBlobBytes({
    required String path,
    required String filePath,
    String? oldPath,
    GitChangeArea? area,
    String? commitOid,
    String? parentOid,
    required bool oldSide,
  });

  /// Loads commit history for the repository containing [path].
  ///
  /// [includeAllRefs] walks every local and remote-tracking branch tip instead
  /// of only HEAD and its upstream. [offset] skips that many visible commits
  /// before taking [limit], which drives paged loading; `hasMore` reports
  /// whether further pages remain.
  /// [includedRefs] walks only these branch/ref tips and their ancestors.
  /// An empty list returns empty history. It takes precedence over perspective
  /// arguments and composes with [filePath].
  /// [filePath] selects an exact workspace-relative file across all branches,
  /// preserving connections through omitted commits. It overrides branch
  /// perspective arguments and pages matching commits only.
  @override
  Future<GitHistoryResult> history(
    String path, {
    int? limit,
    String? baseRef,
    bool includeAllRefs = false,
    List<String>? includedRefs,
    int? offset,
    String? filePath,
  });

  /// Lists files changed by [commitId] compared with its first parent.
  @override
  Future<GitCommitCompareResult> commitCompare({
    required String path,
    required String commitId,
  });

  /// Loads a read-only diff for [commitOid] compared with [parentOid], or the
  /// root empty tree when [parentOid] is null. When [filePath] is omitted, all
  /// files changed by the commit are returned as a combined diff.
  Future<GitDiffResult> commitDiff({
    required String path,
    required String commitOid,
    String? parentOid,
    String? filePath,
    String? oldPath,
    GitDiffWhitespaceMode whitespaceMode = GitDiffWhitespaceMode.normal,
  });

  /// Commits and tree-to-tree patch from merge-base([baseRef], [headRef]) to
  /// [headRef]. When [headRef] is omitted, HEAD is used. This supports both AI
  /// pull-request text generation and exact hosted pull-request ranges.
  Future<GitRangeContext> rangeContext(
    String path, {
    required String baseRef,
    int commitLimit = 40,
    String? headRef,
  });

  /// Branch/upstream/divergence information for the repository containing
  /// [path].
  @override
  Future<GitRepositoryState> repositoryState(String path);

  /// Stages all visible changes under [path], or a single workspace-relative
  /// [filePath] when provided.
  @override
  Future<void> stage({required String path, String? filePath});

  /// Stages visible changes in [area], optionally limited to a workspace
  /// relative file or directory [filePath].
  @override
  Future<void> stageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Removes all visible staged changes under [path] from the index, or a
  /// single workspace-relative [filePath] when provided.
  @override
  Future<void> unstage({required String path, String? filePath});

  /// Removes visible changes in [area] from the index, optionally limited to a
  /// workspace relative file or directory [filePath].
  @override
  Future<void> unstageArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Discards unstaged/untracked changes under [path], or a single
  /// workspace-relative [filePath] when provided.
  @override
  Future<void> discard({required String path, String? filePath});

  /// Discards visible changes in [area], optionally limited to a workspace
  /// relative file or directory [filePath].
  @override
  Future<void> discardArea({
    required String path,
    required GitChangeArea area,
    String? filePath,
  });

  /// Creates a commit from the currently staged index.
  Future<String> commit({required String path, required String message});

  /// Amends the current HEAD commit using the currently staged index.
  Future<String> amendCommit({required String path, required String message});

  /// Detaches HEAD at [commitId], updating the index and working tree.
  /// Local changes overlapping the target commit abort the checkout.
  Future<void> checkoutCommit({required String path, required String commitId});

  /// Reverts [commitId] on the current branch, creating a new commit.
  /// [mainlineParent] is the 1-based parent number required when [commitId]
  /// is a merge commit; it must be null for non-merge commits.
  /// Returns the new commit oid.
  Future<String> revertCommit({
    required String path,
    required String commitId,
    int? mainlineParent,
  });

  /// Moves the current branch tip (or detached HEAD) to [commitId].
  /// [mode] mirrors `git reset --soft|--mixed|--hard`.
  Future<void> resetToCommit({
    required String path,
    required String commitId,
    required GitResetMode mode,
  });

  /// Creates [branch] pointing at [commitId] without switching to it. When
  /// [checkout] is true the new branch also becomes the active branch.
  Future<void> createBranchAtCommit({
    required String path,
    required String commitId,
    required String branch,
    bool checkout = false,
  });

  /// Cherry-picks [commitId] onto the current branch and commits the result,
  /// returning the new commit oid. [mainlineParent] is the 1-based parent
  /// number required when [commitId] is a merge commit; it must be null for
  /// non-merge commits. A conflicted pick aborts and throws
  /// [GitConflictException] rather than leaving a half-finished state.
  Future<String> cherryPickCommit({
    required String path,
    required String commitId,
    int? mainlineParent,
  });

  /// Removes [commitId] from the current branch by replaying its descendants
  /// on top of its parent. Root commits and conflicted replays are rejected.
  Future<void> dropCommit({required String path, required String commitId});

  /// Merges [ref] into the current branch. Returns the merge commit oid, or
  /// null for a fast-forward or already-up-to-date merge. When the merge
  /// produces conflicts the in-progress merge state is left for the user to
  /// resolve and [GitConflictException] is thrown.
  Future<String?> mergeRef({required String path, required String ref});

  /// Rebases the current branch onto [ontoRef]. A conflicted replay aborts
  /// the rebase and throws [GitConflictException].
  Future<void> rebaseOnto({required String path, required String ontoRef});

  /// Creates tag [name] at [commitId]. A non-null [message] produces an
  /// annotated tag; otherwise a lightweight tag is created.
  Future<void> createTag({
    required String path,
    required String commitId,
    required String name,
    String? message,
  });

  /// Deletes the local tag [name].
  Future<void> deleteTag({required String path, required String name});

  /// Pushes tag [name] to [remote] (defaults to `origin`) through the system
  /// git CLI so the credential helper authenticates the push.
  Future<void> pushTag({
    required String path,
    required String name,
    String? remote,
  });

  /// Creates a local branch tracking [remoteBranch] (for example
  /// `origin/feature`) and checks it out. Returns the local branch name.
  Future<String> checkoutRemoteBranch({
    required String path,
    required String remoteBranch,
  });

  /// Deletes [branch] on [remote] through `push --delete`.
  Future<void> deleteRemoteBranch({
    required String path,
    required String remote,
    required String branch,
  });

  /// Renames the local branch [oldName] to [newName].
  Future<void> renameBranch({
    required String path,
    required String oldName,
    required String newName,
  });

  /// Exports [ref] as an archive at [outputPath]. Uses the git CLI because
  /// libgit2 has no archive support.
  Future<void> createArchive({
    required String path,
    required String ref,
    required String outputPath,
    GitArchiveFormat format = GitArchiveFormat.zip,
  });

  /// Lists files changed between [baseRef] and [headRef], like
  /// [commitCompare] but for an arbitrary range.
  Future<GitCommitCompareResult> compareRange({
    required String path,
    required String baseRef,
    required String headRef,
  });

  Future<void> fetch(String path);

  /// Fetches the exact base and head objects for a hosted review and returns
  /// immutable commit IDs for local range resolution.
  Future<GitHostedReviewRange> fetchHostedReviewRange({
    required String path,
    required String remote,
    required String baseBranch,
    required String headSha,
    String? headRemote,
    String? comparisonBaseSha,
    String? mergeCommitSha,
    String? reviewRef,
  });

  /// Promotes fetched objects after the hosted-review tab is persisted.
  @override
  Future<void> persistHostedReviewRange({
    required String path,
    required String retentionId,
  });

  /// Releases the exact objects retained while a hosted-review tab was open.
  @override
  Future<void> releaseHostedReviewRange({
    required String path,
    required String retentionId,
  });

  Future<void> pull(String path);

  Future<void> push(String path);

  /// Fast-forwards a local branch from its upstream without switching the
  /// requesting checkout. Diverged histories are rejected.
  Future<void> pullBranch({required String path, required String branch});

  /// Pushes a selected local branch, independent of the current checkout.
  Future<void> pushBranch({required String path, required String branch});

  @override
  Future<List<GitStashEntry>> listStashes(String path);

  /// Stashes tracked changes for the repository containing [path].
  Future<void> stash(String path);

  Future<void> stashPop({required String path, required int stashIndex});
}
