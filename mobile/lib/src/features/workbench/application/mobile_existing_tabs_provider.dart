import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_existing_tabs_provider.g.dart';

/// The catalog remains on-demand. A mounted view tracks invalidations, but
/// events alone never start a scan. Explicit refresh/reconnect performs a full
/// scan; returning to a retained view can reconcile only changed workspaces.
@riverpod
class MobileExistingTabs extends _$MobileExistingTabs {
  _CatalogReadSession? _session;

  @override
  Future<MobileExistingTabsCatalog> build(String hostId) async {
    var cancelled = false;
    ref.onDispose(() => cancelled = true);
    final (workspace, terminal) = await (
      ref.watch(workspaceClientProvider(hostId).future),
      ref.watch(terminalClientProvider(hostId).future),
    ).wait;
    if (cancelled || !ref.mounted) throw StateError('Catalog cancelled.');
    final session = _CatalogReadSession(workspace, terminal);
    _session = session;
    ref.onDispose(session.dispose);
    return session.read(forceFull: true);
  }

  Future<void> refreshChanges({
    String? visitedWorkspaceId,
    Iterable<String>? visitedWorkspaceIds,
  }) async {
    final session = _session;
    final current = state.value;
    if (session == null ||
        session.disposed ||
        current == null ||
        state.isLoading ||
        state.hasError ||
        !identical(current.workspaceSource, session.workspace) ||
        !identical(current.terminalSource, session.terminal)) {
      return;
    }
    if (visitedWorkspaceId != null) session.markWorkspace(visitedWorkspaceId);
    if (visitedWorkspaceIds != null) {
      for (final id in visitedWorkspaceIds) {
        session.markWorkspace(id);
      }
    }
    final pending = session.pending;
    if (pending != null) return pending;
    if (!session.hasChanges) return;
    final run = _refresh(session, current);
    session.pending = run;
    try {
      await run;
    } finally {
      if (identical(session.pending, run)) session.pending = null;
    }
  }

  Future<void> _refresh(
    _CatalogReadSession session,
    MobileExistingTabsCatalog current,
  ) async {
    state = AsyncData(
      current.withSources(
        session.workspace,
        session.terminal,
        refreshing: true,
      ),
    );
    try {
      final result = await session.read();
      if (ref.mounted && !session.disposed && identical(_session, session)) {
        state = AsyncData(result);
      }
    } on Object catch (error, stack) {
      if (ref.mounted && !session.disposed && identical(_session, session)) {
        state = AsyncError(error, stack);
      }
    }
  }
}

class _CatalogReadSession {
  _CatalogReadSession(this.workspace, this.terminal) {
    _subscriptions.add(terminal.events.listen(_event));
    if (!identical(workspace, terminal)) {
      _subscriptions.add(workspace.events.listen(_event));
    }
  }

  static const maxRetainedWorkspaces = 128;
  static const maxRetainedTabs = 2048;
  final MobileWorkspaceClient workspace;
  final MobileTerminalClient terminal;
  final _subscriptions = <StreamSubscription<MobileRuntimeEvent>>[];
  final _dirty = <String>{};
  bool _fullDirty = false;
  bool _metadataDirty = false;
  bool disposed = false;
  Future<void>? pending;
  Map<String, List<WorkspaceTabSummary>>? _lists;
  Map<String, int> _counts = const {};

  bool get hasChanges => _fullDirty || _metadataDirty || _dirty.isNotEmpty;

  void markWorkspace(String id) {
    if (disposed) return;
    if (id.isEmpty ||
        id.length > 512 ||
        _dirty.length >= maxRetainedWorkspaces) {
      _fullDirty = true;
      _dirty.clear();
      return;
    }
    _dirty.add(id);
  }

  void _event(MobileRuntimeEvent event) {
    if (disposed) return;
    switch (event.name) {
      case 'workspaceTabsChanged':
      case 'terminalTitleChanged':
        final scope = event.payload['workspaceId'];
        if (scope is String && scope.isNotEmpty) {
          markWorkspace(scope);
        } else {
          _fullDirty = true;
        }
      case 'agentPresenceChanged':
      case 'workspaceActivityChanged':
        _metadataDirty = true;
      case 'projectsChanged':
      case 'workspacesChanged':
      case 'workspaceRelationsChanged':
      case 'workspaceTagsChanged':
      case 'runtimeSettingsChanged':
        _fullDirty = true;
    }
  }

  Future<MobileExistingTabsCatalog> read({bool forceFull = false}) async {
    if (disposed) throw StateError('Catalog cancelled.');
    final oldLists = _lists;
    final dirty = Set<String>.of(_dirty);
    var full = forceFull || _fullDirty || oldLists == null;
    _dirty.clear();
    _fullDirty = false;
    _metadataDirty = false;
    final snapshot = await workspace.workspaceSidebarSnapshot();
    if (disposed) throw StateError('Catalog cancelled.');
    final active = {
      for (final item in snapshot.workspaces)
        if (!item.isArchived && item.status == 'active') item.id,
    };
    // An unexpected scope is not evidence that other lists are unchanged.
    if (!full &&
        dirty.any((id) => !active.contains(id) && !oldLists.containsKey(id))) {
      full = true;
    }
    final newCounts = snapshot.terminalTabCountByWorkspaceId;
    final nextLists = <String, List<WorkspaceTabSummary>>{};
    var retainedTabs = 0;
    var retain = active.length <= maxRetainedWorkspaces;
    final catalog = await loadMobileExistingTabs(
      snapshot: snapshot,
      isCancelled: () => disposed,
      listTabs: (id) async {
        final reusable =
            !full && !dirty.contains(id) && _counts[id] == newCounts[id]
            ? (oldLists?[id])
            : null;
        final List<WorkspaceTabSummary> tabs;
        if (reusable != null) {
          tabs = reusable;
        } else {
          tabs = List.unmodifiable(
            (await terminal.listTabs(id)).where(
              (tab) =>
                  tab.isTerminal &&
                  tab.workspaceId == id &&
                  tab.id.isNotEmpty &&
                  tab.terminalSessionId.isNotEmpty &&
                  !tab.hasMalformedTransferEvidence,
            ),
          );
        }
        if (!disposed && retain) {
          retainedTabs += tabs.length;
          if (retainedTabs > maxRetainedTabs) {
            retain = false;
            nextLists.clear();
          } else {
            nextLists[id] = tabs;
          }
        }
        return tabs;
      },
    );
    if (disposed) throw StateError('Catalog cancelled.');
    // Failed reads have no entry in nextLists and are retried on the next
    // reconciliation. Duplicates remain in these lists until global identity
    // checks run again; never cache a single arbitrarily chosen owner.
    _lists = retain ? nextLists : null;
    _counts = retain ? Map.of(newCounts) : const {};
    if (catalog.unavailableWorkspaces.isNotEmpty) {
      for (final failed in catalog.unavailableWorkspaces) {
        markWorkspace(failed.id);
      }
    }
    return catalog.withSources(workspace, terminal);
  }

  void dispose() {
    disposed = true;
    _lists = null;
    _counts = const {};
    _dirty.clear();
    for (final sub in _subscriptions) {
      unawaited(sub.cancel());
    }
    _subscriptions.clear();
  }
}
