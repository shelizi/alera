import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_tab_visit_cache.g.dart';

typedef WorkspaceTabSelection = ({String tabId, String sessionId});
typedef WorkspaceTabScope = (String, String);

/// App-local, bounded metadata only. Never keeps a Host, PTY, controller or
/// subscription alive. A cached list is presentation-only, never an RPC
/// authority or a substitute for a fresh listTabs response.
@Riverpod(keepAlive: true)
WorkspaceTabVisitCache workspaceTabVisitCache(Ref ref) =>
    WorkspaceTabVisitCache();

class WorkspaceTabVisitCache {
  static const maxWorkspaces = 24;
  static const maxTabsPerWorkspace = 64;
  static const maxIdentityLength = 512;
  static const maxTitleLength = 256;

  final _visits = <WorkspaceTabScope, _WorkspaceTabVisit>{};

  int get length => _visits.length;

  _WorkspaceTabVisit _touch(WorkspaceTabScope scope) {
    final visit = _visits.remove(scope) ?? _WorkspaceTabVisit();
    _visits[scope] = visit;
    while (_visits.length > maxWorkspaces) {
      _visits.remove(_visits.keys.first);
    }
    return visit;
  }

  bool _validScope(WorkspaceTabScope scope) =>
      _validId(scope.$1) && _validId(scope.$2);

  bool _validId(String id) => id.isNotEmpty && id.length <= maxIdentityLength;

  WorkspaceTabSelection? selectionFor(WorkspaceTabScope scope) =>
      _visits[scope]?.selection;

  void rememberSelection(WorkspaceTabScope scope, WorkspaceTabSummary tab) {
    if (!_validScope(scope) ||
        tab.workspaceId != scope.$2 ||
        !tab.isTerminal ||
        !_validId(tab.id) ||
        !_validId(tab.terminalSessionId)) {
      return;
    }
    _touch(scope).selection = (tabId: tab.id, sessionId: tab.terminalSessionId);
  }

  void recordTabs(
    WorkspaceTabScope scope,
    Object source,
    List<WorkspaceTabSummary> tabs,
  ) {
    if (!_validScope(scope)) return;
    final visit = _touch(scope);
    final scoped = tabs.where((tab) => tab.workspaceId == scope.$2);
    final selection = visit.selection;
    if (selection != null &&
        !scoped.any(
          (tab) =>
              tab.isTerminal &&
              tab.id == selection.tabId &&
              tab.terminalSessionId == selection.sessionId,
        )) {
      visit.selection = null;
    }
    // Never show a truncated list as if it were the complete workspace.
    final candidates = scoped.take(maxTabsPerWorkspace + 1).toList();
    visit.source = WeakReference(source);
    if (candidates.length > maxTabsPerWorkspace ||
        candidates.any(
          (tab) =>
              !_validId(tab.id) ||
              !_validId(tab.terminalSessionId) ||
              tab.kind.length > 64,
        )) {
      visit.tabs = null;
      return;
    }
    visit.tabs = List.unmodifiable([
      for (final tab in candidates)
        WorkspaceTabSummary(
          id: tab.id,
          workspaceId: tab.workspaceId,
          kind: tab.kind,
          title: tab.displayTitle.length <= maxTitleLength
              ? tab.displayTitle
              : String.fromCharCodes(
                  tab.displayTitle.runes.take(maxTitleLength),
                ),
          payload: Map.unmodifiable(<String, Object?>{
            if (tab.isTerminal) 'terminalSessionId': tab.terminalSessionId,
            if (tab.isPinned) 'pinned': true,
          }),
        ),
    ]);
  }

  List<WorkspaceTabSummary>? cachedTabs(
    WorkspaceTabScope scope,
    Object source,
  ) {
    final visit = _visits[scope];
    if (visit == null || !identical(visit.source?.target, source)) return null;
    _touch(scope);
    return visit.tabs;
  }

  void forgetTab(WorkspaceTabScope scope, String tabId) {
    final visit = _visits[scope];
    if (visit == null) return;
    if (visit.selection?.tabId == tabId) visit.selection = null;
    final tabs = visit.tabs;
    if (tabs != null) {
      visit.tabs = List.unmodifiable(tabs.where((tab) => tab.id != tabId));
    }
  }
}

class _WorkspaceTabVisit {
  WeakReference<Object>? source;
  List<WorkspaceTabSummary>? tabs;
  WorkspaceTabSelection? selection;
}
