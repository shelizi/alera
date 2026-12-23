import 'package:alera/src/shared/infra/git/git_backend.dart';

/// User-facing validation or precondition failure raised before creating a
/// local branch from the status bar switcher.
final class const BranchCreateLocalException(final String message)
    implements Exception {
  @override
  String toString() => message;
}

class const BranchCreateLocalResult({
  required final String branch,
  required final bool switched,
  final String? switchError,
});

/// Creates a local branch at the current HEAD commit in [path] and optionally
/// switches to it through [switchToBranch]. No remote upstream, overwrite, or
/// stash is performed.
final class BranchCreateLocalService {
  const BranchCreateLocalService(this._git);

  final GitBackend _git;

  Future<BranchCreateLocalResult> create({
    required String path,
    required String expectedCurrentBranch,
    required String branchName,
    required bool switchAfterCreate,
    Future<void> Function(String branch)? switchToBranch,
    bool Function()? hasUnsavedEditorChanges,
  }) async {
    final name = branchName.trim();
    if (name.isEmpty) {
      throw const BranchCreateLocalException('Branch name is required.');
    }
    if (!await _git.isValidBranchName(name)) {
      throw const BranchCreateLocalException(
        'Enter a valid local branch name.',
      );
    }
    if (await _git.currentBranch(path) != expectedCurrentBranch) {
      throw const BranchCreateLocalException(
        'Branch context changed. Close and reopen branch search.',
      );
    }
    final state = await _git.repositoryState(path);
    if (!state.hasHeadCommit) {
      throw const BranchCreateLocalException(
        'A branch requires an existing commit.',
      );
    }
    if (state.hasConflicts || state.mergeInProgress) {
      throw const BranchCreateLocalException(
        'Finish the current Git operation before creating a branch.',
      );
    }
    if (await _git.branchExists(path, name)) {
      throw const BranchCreateLocalException(
        'Name already exists. Choose a different name.',
      );
    }
    if (switchAfterCreate && (hasUnsavedEditorChanges?.call() ?? false)) {
      throw const BranchCreateLocalException(
        'Save unsaved editor buffers before changing Git',
      );
    }
    if (switchAfterCreate) {
      final status = await _git.status(path);
      if (status.entries.isNotEmpty) {
        throw const BranchCreateLocalException(
          'Save, commit, or stash working tree changes before switching, or clear "Switch After Creating".',
        );
      }
    }
    if (await _git.currentBranch(path) != expectedCurrentBranch) {
      throw const BranchCreateLocalException(
        'Branch context changed. Close and reopen branch search.',
      );
    }

    await _git.createBranchAtCommit(
      path: path,
      commitId: 'HEAD',
      branch: name,
      checkout: false,
    );
    if (!switchAfterCreate || switchToBranch == null) {
      return BranchCreateLocalResult(branch: name, switched: false);
    }

    // Once created, keep the branch and report any late checkout failure as a
    // partial outcome instead of claiming the switch succeeded.
    try {
      if (hasUnsavedEditorChanges?.call() ?? false) {
        return BranchCreateLocalResult(
          branch: name,
          switched: false,
          switchError: 'Save unsaved editor buffers before changing Git',
        );
      }
      if (await _git.currentBranch(path) != expectedCurrentBranch) {
        return BranchCreateLocalResult(
          branch: name,
          switched: false,
          switchError: 'Current branch changed after creation.',
        );
      }
      await switchToBranch(name);
      return BranchCreateLocalResult(branch: name, switched: true);
    } catch (error) {
      return BranchCreateLocalResult(
        branch: name,
        switched: false,
        switchError: error.toString(),
      );
    }
  }
}
