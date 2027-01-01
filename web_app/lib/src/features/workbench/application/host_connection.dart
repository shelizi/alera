import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/connection_return.dart';
import 'package:alera_web/src/features/workbench/application/host_heartbeat.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/domain/web_host_retry_policy.dart';
import 'package:alera_web/src/features/workbench/infra/network_restored.dart';
import 'package:flutter/foundation.dart' show debugPrint;
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'host_connection.g.dart';

/// Projects, workspaces and running Agents of a Host, in the Host's order.
class const HostCatalog({
  required final List<ProjectSummary> projects,
  required final List<WorkspaceSummary> workspaces,
  final List<AgentPresenceSummary> agents = const [],

  /// Sections, tags and view preferences. Null with an older Host.
  final WorkspaceSidebarSnapshot? snapshot,
}) {
  WorkspaceSummary? workspace(String? id) =>
      workspaces.where((workspace) => workspace.id == id).firstOrNull;

  List<AgentPresenceSummary> agentsOf(String workspaceId) => [
    for (final agent in agents)
      if (agent.workspaceId == workspaceId) agent,
  ];

  List<WorkspaceSummary> get archived => [
    for (final workspace in workspaces)
      if (workspace.isArchived && workspace.status == 'active') workspace,
  ];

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
  final _retryPolicy = WebHostRetryPolicy();

  @override
  Future<MobileRuntimeClient> build(String runtimeId) async {
    final session = ref.watch(webAccountControllerProvider);
    if (session == null) throw StateError('Sign in to connect to this Host.');
    final MobileRuntimeClient client;
    try {
      client = await session.connect(runtimeId);
    } on Object catch (error) {
      if (ref.mounted && _retryPolicy.shouldRetry(error)) _scheduleRetry(error);
      rethrow;
    }
    _retryPolicy.connected();
    if (!ref.mounted) {
      await client.dispose();
      throw const RuntimeConnectionLost();
    }
    // Connecting is not enough: a Host that drops every new peer would
    // otherwise be retried at full speed forever.
    final stable = Timer(_stableAfter, () => _failures = 0);
    void lose(Object error, StackTrace stackTrace) {
      // Or it would forget the failures while this one is still being retried.
      stable.cancel();
      final reopen = _retryPolicy.connectionLost(error);
      state = AsyncError(error, stackTrace);
      if (reopen) _scheduleRetry(error);
    }

    late final HostHeartbeat heartbeat;
    final failures = client.connectionFailures.listen((failure) {
      final (error, stackTrace) = failure;
      heartbeat.stop();
      lose(error, stackTrace ?? StackTrace.current);
    });
    heartbeat = HostHeartbeat(
      client: client,
      onSilent: () {
        lose(const RuntimeConnectionLost(), StackTrace.current);
        unawaited(client.dispose());
      },
    )..start();
    final stopWatching = watchConnectionReturn(
      network: networkRestored(),
      onLeave: heartbeat.pause,
      onReturn: heartbeat.wake,
      onNetwork: heartbeat.networkRestored,
    );
    ref.onDispose(() {
      heartbeat.stop();
      stopWatching();
      stable.cancel();
      unawaited(failures.cancel());
      unawaited(client.dispose());
    });
    return client;
  }

  void _scheduleRetry(Object error) {
    final timer = Timer(hostRetryDelay(_failures++, error), ref.invalidateSelf);
    // Someone looks at the page again or the network is back, so nothing waits
    // for the backoff, except a limit the server set.
    final stopWatching =
        error is AleraCloudException && error.retryAfter != null
        ? null
        : watchConnectionReturn(
            network: networkRestored(),
            onReturn: ref.invalidateSelf,
            onNetwork: ref.invalidateSelf,
          );
    ref.onDispose(() {
      timer.cancel();
      stopWatching?.call();
    });
  }
}

/// Runs [read], and again whenever the Host reports one of [events].
Future<T> _live<T>(
  Ref ref,
  MobileRuntimeClient client,
  Set<String> events,
  Future<T> Function() read, {
  String? workspaceId,
  void Function(String event)? onChange,
}) async {
  if (!ref.mounted) throw const RuntimeConnectionLost();
  final gate = MobileListRefreshGate(() {
    if (ref.mounted) ref.invalidateSelf();
  });
  final subscription = client.events.listen((event) {
    final scope = event.payload['workspaceId'];
    // An event without a scope concerns every workspace.
    final concerned =
        workspaceId == null ||
        scope is! String ||
        scope.isEmpty ||
        scope == workspaceId;
    if (concerned && events.contains(event.name)) {
      onChange?.call(event.name);
      gate.changed(coalesce: true);
    }
  });
  ref.onDispose(() {
    gate.dispose();
    unawaited(subscription.cancel());
  });
  try {
    return await read();
  } finally {
    gate.settled();
  }
}

@Riverpod(retry: neverRetry)
Future<HostCatalog> hostCatalog(Ref ref, String runtimeId) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final reasons = sidebarReloads.started(runtimeId);
  final catalog = await _live(
    ref,
    client,
    const {
      'projectsChanged',
      'workspacesChanged',
      'workspaceRelationsChanged',
      'agentPresenceChanged',
      'workspaceSectionsChanged',
      'workspaceTagsChanged',
      'workspaceTabsChanged',
      'workspaceActivityChanged',
      'runtimeSettingsChanged',
    },
    () async {
      if (client.supportsWorkspaceSidebarParity) {
        final snapshot = await client.workspaceSidebarSnapshot();
        return HostCatalog(
          projects: snapshot.projects,
          workspaces: snapshot.workspaces,
          agents: snapshot.agentPresence,
          snapshot: snapshot,
        );
      }
      final (projects, workspaces) = await (
        client.listProjects(),
        client.listWorkspaces(),
      ).wait;
      return HostCatalog(projects: projects, workspaces: workspaces);
    },
    onChange: (event) => sidebarReloads.noted(runtimeId, event),
  );
  final tally = sidebarReloads.loaded(
    reasons,
    workspaces: catalog.workspaces.length,
    agents: catalog.agents.length,
  );
  if (tally != null) debugPrint(tally);
  return catalog;
}

@Riverpod(retry: neverRetry)
Future<List<WorkspaceTabSummary>> terminalTabs(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return _live(
    ref,
    client,
    const {'workspaceTabsChanged', 'terminalTitleChanged'},
    workspaceId: workspaceId,
    () async => [
      for (final tab in await client.listTabs(workspaceId))
        if (tab.isTerminal) tab,
    ],
  );
}

/// Agents this Host can start, or null when it cannot start any.
@Riverpod(retry: neverRetry)
Future<MobileAgentTerminalCatalog?> agentChoices(
  Ref ref,
  String runtimeId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.supportsAgentTerminals
      ? await client.listAgentTerminalChoices()
      : null;
}

@Riverpod(retry: neverRetry)
Future<MobileWorkspaceGitStatus> workspaceGitStatus(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.loadLongWorkspaceGitStatus(workspaceId);
}

/// Null when the Host cannot synchronize this workspace.
@Riverpod(retry: neverRetry)
Future<MobileGitSyncState?> workspaceSyncState(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.supportsWorkspaceGitSync
      ? await client.loadWorkspaceGitSyncState(workspaceId)
      : null;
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
Future<({String patch, bool truncated})> workspaceFileChanges(
  Ref ref,
  String runtimeId,
  String workspaceId,
  WorkbenchDocument document, {

  /// The whole file instead of a few lines around each change.
  bool wholeFile = false,
}) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  if (document.commit case final commit?) {
    final diff = await client.loadWorkspaceGitBranchRevisionPatch(
      workspaceId: workspaceId,
      baseCommit: document.baseCommit,
      targetCommit: commit,
      relativePath: document.path,
      fullContext: wholeFile,
    );
    return (patch: diff.patch, truncated: diff.truncated);
  }
  final diff = client.supportsWorkspaceGitDiffArea
      ? await client.diffWorkspaceFileArea(
          workspaceId: workspaceId,
          relativePath: document.path,
          area: document.area!,
          fullContext: wholeFile,
        )
      : await client.diffWorkspaceFile(
          workspaceId: workspaceId,
          relativePath: document.path,
        );
  return (patch: diff.patch, truncated: diff.truncated);
}

/// The Host's list of file names, kept while a search is open.
@Riverpod(retry: neverRetry)
Future<MobileWorkspaceQuickOpenSession> workspaceFileIndex(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final index = await client.startWorkspaceQuickOpen(workspaceId);
  void stop() => client.stopWorkspaceQuickOpen(index).ignore();
  if (!ref.mounted) {
    stop();
    throw const RuntimeConnectionLost();
  }
  ref.onDispose(stop);
  return index;
}

@Riverpod(retry: neverRetry)
Future<List<MobileWorkspaceQuickOpenMatch>> workspaceFileSearch(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String query,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final index = await ref.watch(
    workspaceFileIndexProvider(runtimeId, workspaceId).future,
  );
  return client.searchWorkspaceQuickOpen(index, query, limit: 50);
}

/// Re-reads what is on screen when files of the workspace change on the Host.
/// Watch it for as long as the workspace is shown.
@riverpod
void workspaceFileWatch(Ref ref, String runtimeId, String workspaceId) {
  final client = ref.watch(hostConnectionProvider(runtimeId)).value;
  final observer = MobileWorkspaceChangeObserver(
    onChanged: () => refreshWorkspaceFiles(ref.invalidate),
  )..bind(client, workspaceId);
  ref.onDispose(observer.dispose);
}

/// Only the workspace on screen has live providers, so whole families will do.
void refreshWorkspaceFiles(void Function(ProviderOrFamily) invalidate) {
  invalidate(workspaceGitStatusProvider);
  invalidate(workspaceSyncStateProvider);
  invalidate(workspaceDirectoryProvider);
  invalidate(workspaceFileTextProvider);
  invalidate(workspaceFileChangesProvider);
}
