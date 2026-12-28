/// The runtime host deletes the local branch too when it is asked to.
const String workspaceRemovalBranchChoiceCapability =
    'workspaceRemovalBranchChoiceV1';

/// The user wants the local branch deleted together with its worktree.
class const WorkspaceBranchRemoval({
  /// [WorkspaceBranchNotMergedException.tip], once the user confirmed again.
  final String? confirmedUnmergedTip,
});

/// The runtime changed nothing yet and asks for a second confirmation.
class const WorkspaceBranchNotMergedException({
  required final String branch,
  required final String tip,

  /// Commits that are neither in the default branch nor pushed. Null when Git
  /// cannot tell.
  final int? commits,
}) implements Exception {
  /// The code of the refusal, or null for any other one.
  static WorkspaceBranchNotMergedException? fromConflict(
    String code,
    Map<String, Object?> details,
  ) {
    if (code != 'workspaceBranchNotMerged') return null;
    return switch (details) {
      {'branch': final String branch, 'tip': final String tip} =>
        WorkspaceBranchNotMergedException(
          branch: branch,
          tip: tip,
          commits: (details['commits'] as num?)?.toInt(),
        ),
      _ => null,
    };
  }

  @override
  String toString() => 'Branch "$branch" is not merged';
}
