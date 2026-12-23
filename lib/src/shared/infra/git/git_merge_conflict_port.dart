import 'package:alera/src/shared/infra/git/git_merge_conflict_models.dart';

/// Narrow boundary for inspecting, resolving, and aborting an in-progress Git
/// merge without depending on the full [GitBackend] surface.
abstract interface class GitMergeConflictPort {
  Future<bool> mergeInProgress(String path);

  Future<List<String>> mergeConflictedPaths(String path);

  Future<GitMergeConflictPreview> mergeConflictPreview({
    required String path,
    required String filePath,
  });

  /// Resolves [filePath] using the whole-file current (`ours: true`) or
  /// incoming (`ours: false`) index stage. Does not commit.
  Future<void> resolveMergeConflict({
    required String path,
    required String filePath,
    required bool ours,
  });

  /// Writes custom merged UTF-8 [content] to [filePath] and clears its
  /// conflict stages in the index. Does not commit.
  Future<void> resolveMergeConflictContent({
    required String path,
    required String filePath,
    required String content,
  });

  /// Aborts the in-progress merge using `git merge --abort`.
  Future<void> abortMergeInProgress(String path);
}
