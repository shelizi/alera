import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:flutter/services.dart';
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
  static const maxDraftEntries = 24;
  static const maxDraftCodeUnits = 64 * 1024;
  static const maxTotalDraftCodeUnits = 256 * 1024;

  final _visits = <WorkspaceTabScope, _WorkspaceTabVisit>{};
  final _drafts = <(String, String, String, String), _TerminalDraft>{};
  int _draftCodeUnits = 0;

  int get draftCount => _drafts.length;
  int get draftCodeUnits => _draftCodeUnits;

  int get length => _visits.length;

  _WorkspaceTabVisit _touch(WorkspaceTabScope scope) {
    final visit = _visits.remove(scope) ?? _WorkspaceTabVisit();
    _visits[scope] = visit;
    while (_visits.length > maxWorkspaces) {
      final evicted = _visits.keys.first;
      _visits.remove(evicted);
      _removeDraftsWhere((key, _) => (key.$1, key.$2) == evicted);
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
    final sessions = {
      for (final tab in scoped)
        if (tab.isTerminal) tab.id: tab.terminalSessionId,
    };
    _removeDraftsWhere(
      (key, draft) =>
          (key.$1, key.$2) == scope &&
          (!identical(draft.source.target, source) ||
              sessions[key.$3] != key.$4),
    );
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

  (String, String, String, String) _draftKey(
    WorkspaceTabScope scope,
    WorkspaceTabSummary tab,
  ) => (scope.$1, scope.$2, tab.id, tab.terminalSessionId);

  TextEditingValue? draftFor(
    WorkspaceTabScope scope,
    WorkspaceTabSummary tab,
    Object source,
  ) {
    final key = _draftKey(scope, tab);
    final draft = _drafts[key];
    if (draft == null || !identical(draft.source.target, source)) return null;
    _drafts.remove(key);
    _drafts[key] = draft;
    return draft.value;
  }

  /// Store only user-authored, unsent text in memory. No IME composing range,
  /// full tab payload, controller or strong client reference is retained.
  void rememberDraft(
    WorkspaceTabScope scope,
    WorkspaceTabSummary tab,
    Object source,
    TextEditingValue value,
  ) {
    final visit = _visits[scope];
    if (visit == null ||
        !identical(visit.source?.target, source) ||
        tab.workspaceId != scope.$2 ||
        !tab.isTerminal ||
        !_validId(tab.id) ||
        !_validId(tab.terminalSessionId)) {
      return;
    }
    final key = _draftKey(scope, tab);
    _removeDraft(key);
    if (value.text.isEmpty || value.text.length > maxDraftCodeUnits) return;
    _drafts[key] = _TerminalDraft(
      WeakReference(source),
      value.copyWith(composing: TextRange.empty),
    );
    _draftCodeUnits += value.text.length;
    while (_drafts.length > maxDraftEntries ||
        _draftCodeUnits > maxTotalDraftCodeUnits) {
      _removeDraft(_drafts.keys.first);
    }
  }

  void _removeDraft((String, String, String, String) key) {
    final removed = _drafts.remove(key);
    if (removed != null) _draftCodeUnits -= removed.value.text.length;
  }

  void _removeDraftsWhere(
    bool Function((String, String, String, String), _TerminalDraft) predicate,
  ) {
    final keys = _drafts.entries
        .where((entry) => predicate(entry.key, entry.value))
        .map((entry) => entry.key)
        .toList();
    for (final key in keys) {
      _removeDraft(key);
    }
  }

  void forgetHost(String hostId) {
    _removeDraftsWhere((key, _) => key.$1 == hostId);
    _visits.removeWhere((scope, _) => scope.$1 == hostId);
  }

  void forgetTab(WorkspaceTabScope scope, String tabId) {
    _removeDraftsWhere(
      (key, _) => (key.$1, key.$2) == scope && key.$3 == tabId,
    );
    final visit = _visits[scope];
    if (visit == null) return;
    if (visit.selection?.tabId == tabId) visit.selection = null;
    final tabs = visit.tabs;
    if (tabs != null) {
      visit.tabs = List.unmodifiable(tabs.where((tab) => tab.id != tabId));
    }
  }
}

class _TerminalDraft {
  const _TerminalDraft(this.source, this.value);
  final WeakReference<Object> source;
  final TextEditingValue value;
}

class _WorkspaceTabVisit {
  WeakReference<Object>? source;
  List<WorkspaceTabSummary>? tabs;
  WorkspaceTabSelection? selection;
}
