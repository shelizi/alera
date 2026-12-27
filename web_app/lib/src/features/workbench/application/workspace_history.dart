import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/keep_unused.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_history.g.dart';

/// The commits of a [view], newest first.
@Riverpod(retry: neverRetry)
class WorkspaceHistory extends _$WorkspaceHistory {
  Future<void>? _loading;

  @override
  Future<MobileWorkspaceGitHistory> build(
    String runtimeId,
    String workspaceId, {
    required HistoryView view,
  }) async {
    // Its tab may be in the background for a while.
    ref.keepUnused();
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
    return _read(client);
  }

  Future<MobileWorkspaceGitHistory> _read(
    MobileRuntimeClient client, [
    MobileGitHistoryCursor? cursor,
  ]) => client.loadWorkspaceGitHistoryPage(
    workspaceId,
    scope: view.scope,
    selectedBranch: switch (view.branch) {
      final name? => .new(name: name, remote: view.remote),
      null => null,
    },
    cursor: cursor,
  );

  /// Adds the next page. A history that changed meanwhile starts over.
  Future<void> loadMore() =>
      _loading ??= _loadMore().whenComplete(() => _loading = null);

  Future<void> _loadMore() async {
    final shown = state.value;
    final cursor = shown?.nextCursor;
    if (state.isLoading || cursor == null) return;
    try {
      final client = await ref.read(hostConnectionProvider(runtimeId).future);
      final page = await _read(client, cursor);
      if (!ref.mounted || !identical(state.value, shown)) return;
      state = AsyncData(appendMobileGitHistoryPage(shown!, page));
    } on Object {
      if (ref.mounted && identical(state.value, shown)) ref.invalidateSelf();
    }
  }
}

/// Which commits lead to the newest one of a branch, as far back as the Host
/// lists them.
@Riverpod(retry: neverRetry)
Future<CommitParents> branchParents(
  Ref ref,
  String runtimeId,
  String workspaceId, {
  required String branch,
  required bool remote,

  /// Its newest commit, so that a new one is noticed.
  required String tip,
}) async {
  ref.keepUnused();
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final parents = <String, List<String>>{};
  MobileGitHistoryCursor? cursor;
  do {
    final page = await client.loadWorkspaceGitHistoryPage(
      workspaceId,
      scope: .all,
      selectedBranch: .new(name: branch, remote: remote),
      cursor: cursor,
      limit: 100,
    );
    parents.addAll(parentsOf(page.commits));
    cursor = page.nextCursor;
  } while (cursor != null && ref.mounted);
  return parents;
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
