import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_history.g.dart';

/// Commits of the current branch, or of all branches, newest first.
@Riverpod(retry: neverRetry)
class WorkspaceHistory extends _$WorkspaceHistory {
  /// How long the loaded commits stay while their tab is in the background.
  static const _keptFor = Duration(minutes: 5);

  bool _loading = false;

  @override
  Future<MobileWorkspaceGitHistory> build(
    String runtimeId,
    String workspaceId, {
    required bool allBranches,
  }) async {
    final link = ref.keepAlive();
    Timer? unused;
    ref
      ..onCancel(() => unused = Timer(_keptFor, link.close))
      ..onResume(() => unused?.cancel())
      ..onDispose(() => unused?.cancel());
    // Files change all the time. Only a new commit, branch or fetch matters.
    final head = ref.watch(
      workspaceSyncStateProvider(runtimeId, workspaceId).selectAsync(
        (state) => (state?.branch, state?.headOid, state?.ahead, state?.behind),
      ),
    );
    final client = await ref.watch(hostConnectionProvider(runtimeId).future);
    try {
      await head;
    } on Object {
      // The history can still be readable.
    }
    return client.loadWorkspaceGitHistoryPage(workspaceId, scope: _scope);
  }

  MobileGitBranchScope get _scope => allBranches ? .all : .head;

  /// Adds the next page. A history that changed meanwhile starts over.
  Future<void> loadMore() async {
    final shown = state.value;
    final cursor = shown?.nextCursor;
    if (_loading || state.isLoading || cursor == null) return;
    _loading = true;
    try {
      final client = await ref.read(hostConnectionProvider(runtimeId).future);
      final page = await client.loadWorkspaceGitHistoryPage(
        workspaceId,
        scope: _scope,
        cursor: cursor,
      );
      if (!ref.mounted || !identical(state.value, shown)) return;
      state = AsyncData(appendMobileGitHistoryPage(shown!, page));
    } on Object {
      if (ref.mounted && identical(state.value, shown)) ref.invalidateSelf();
    } finally {
      _loading = false;
    }
  }
}

/// Files changed by [commit], compared with its first parent.
@Riverpod(retry: neverRetry)
Future<MobileWorkspaceGitComparison> commitFiles(
  Ref ref,
  String runtimeId,
  String workspaceId, {
  required String commit,
  required String? baseCommit,
}) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.compareWorkspaceGitBranchCommits(
    workspaceId: workspaceId,
    baseCommit: baseCommit,
    targetCommit: commit,
  );
}
