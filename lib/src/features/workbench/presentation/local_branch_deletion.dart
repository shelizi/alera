import 'package:alera/src/features/workbench/presentation/workspace_git_history_ref_dialogs.dart';
import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:flutter/material.dart';

/// Asks before deleting [branch], and asks again when Git reports commits that
/// were not merged. Returns whether the branch was deleted. Any other failure,
/// such as a branch checked out in a worktree, is thrown to the caller because
/// forcing would not help. [onBusyChanged] reports only the Git work, not the
/// time spent waiting for an answer.
Future<bool> confirmAndDeleteLocalBranch({
  required BuildContext context,
  required GitBackend backend,
  required String path,
  required String branch,
  ValueChanged<bool>? onBusyChanged,
}) async {
  Future<void> delete({required bool force}) async {
    onBusyChanged?.call(true);
    try {
      await backend.deleteBranch(repoPath: path, branch: branch, force: force);
    } finally {
      onBusyChanged?.call(false);
    }
  }

  if (!await showGitHistoryDeleteBranchConfirmation(context, branch) ||
      !context.mounted) {
    return false;
  }
  try {
    await delete(force: false);
    return true;
  } on GitConflictException {
    if (!context.mounted ||
        !await showGitHistoryForceDeleteBranchConfirmation(context, branch)) {
      return false;
    }
  }
  await delete(force: true);
  return true;
}
