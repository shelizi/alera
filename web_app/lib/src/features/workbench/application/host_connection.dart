import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'host_connection.g.dart';

/// Projects and workspaces of a Host, in the order the Host returned them.
class const HostCatalog({
  required final List<ProjectSummary> projects,
  required final List<WorkspaceSummary> workspaces,
}) {
  List<WorkspaceSummary> workspacesOf(String projectId) => [
    for (final workspace in workspaces)
      if (workspace.projectId == projectId && !workspace.isArchived) workspace,
  ];
}

/// The live client of one Host. A lost transport reconnects with backoff.
@Riverpod(retry: neverRetry)
class HostConnection extends _$HostConnection {
  static const _stableAfter = Duration(seconds: 30);

  int _failures = 0;

  @override
  Future<MobileRuntimeClient> build(String runtimeId) async {
    final session = ref.watch(webAccountControllerProvider);
    if (session == null) throw StateError('Sign in to connect to this Host.');
    final MobileRuntimeClient client;
    try {
      client = await session.connect(runtimeId);
    } on Object catch (error) {
      if (ref.mounted && isRetryableHostFailure(error)) _scheduleRetry(error);
      rethrow;
    }
    if (!ref.mounted) {
      await client.dispose();
      throw const RuntimeConnectionLost();
    }
    // Connecting is not enough: a Host that drops every new peer would
    // otherwise be retried at full speed forever.
    final stable = Timer(_stableAfter, () => _failures = 0);
    final failures = client.connectionFailures.listen((failure) {
      final (error, stackTrace) = failure;
      state = AsyncError(error, stackTrace ?? StackTrace.current);
      if (isRetryableHostFailure(error)) _scheduleRetry(error);
    });
    ref.onDispose(() {
      stable.cancel();
      unawaited(failures.cancel());
      unawaited(client.dispose());
    });
    return client;
  }

  void _scheduleRetry(Object error) {
    final timer = Timer(hostRetryDelay(_failures++, error), ref.invalidateSelf);
    ref.onDispose(timer.cancel);
  }
}

@Riverpod(retry: neverRetry)
Future<HostCatalog> hostCatalog(Ref ref, String runtimeId) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final (projects, workspaces) = await (
    client.listProjects(),
    client.listWorkspaces(),
  ).wait;
  return HostCatalog(projects: projects, workspaces: workspaces);
}

@Riverpod(retry: neverRetry)
Future<List<WorkspaceTabSummary>> terminalTabs(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final tabs = await client.listTabs(workspaceId);
  return [
    for (final tab in tabs)
      if (tab.isTerminal) tab,
  ];
}

@Riverpod(retry: neverRetry)
Future<MobileWorkspaceGitStatus> workspaceGitStatus(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.loadWorkspaceGitStatus(workspaceId);
}

/// One folder of the workspace, folders first.
@Riverpod(retry: neverRetry)
Future<List<MobileWorkspaceDirectoryEntry>> workspaceDirectory(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String relativePath,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final entries = <MobileWorkspaceDirectoryEntry>[];
  // A folder this large cannot be browsed usefully as one list.
  const limit = 2000;
  for (var more = true; more && entries.length < limit;) {
    final page = await client.listWorkspaceDirectory(
      workspaceId: workspaceId,
      relativePath: relativePath,
      offset: entries.length,
      limit: maxMobileWorkspaceDirectoryPageEntries,
      showHidden: true,
    );
    entries.addAll(page.items);
    more = page.hasMore && page.items.isNotEmpty;
  }
  return [
    ...entries.where((entry) => entry.isDirectory),
    ...entries.where((entry) => !entry.isDirectory),
  ];
}

@Riverpod(retry: neverRetry)
Future<MobileWorkspaceTextPreview> workspaceFileText(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String relativePath,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return loadWorkspaceTextPreview(
    (offset, length) => client.readWorkspaceFile(
      workspaceId: workspaceId,
      relativePath: relativePath,
      offset: offset,
      length: length,
    ),
  );
}

@Riverpod(retry: neverRetry)
Future<MobileWorkspaceFileDiff> workspaceFileChanges(
  Ref ref,
  String runtimeId,
  String workspaceId,
  WorkbenchDocument document,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.supportsWorkspaceGitDiffArea
      ? client.diffWorkspaceFileArea(
          workspaceId: workspaceId,
          relativePath: document.path,
          area: document.area!,
        )
      : client.diffWorkspaceFile(
          workspaceId: workspaceId,
          relativePath: document.path,
        );
}
