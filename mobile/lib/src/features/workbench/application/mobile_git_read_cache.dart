import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_graph.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter_riverpod/flutter_riverpod.dart';

typedef MobileGitReadKey = ({
  String host,
  String workspace,
  String view,
  Object? perspective,
});

/// Bounded presentation-only selection of a desktop working-tree diff tab.
typedef MobileGitDiffVisit = ({
  String path,
  MobileGitDiffArea area,
  bool fullContext,
});

/// UI-only reading state, scoped to the exact Host, workspace, tab, path,
/// area and context mode. No patch text or authorization is stored here.
typedef MobileGitPatchViewport = ({
  MobileGitPatchMode mode,
  bool changesOnly,
  String query,
  int match,
  double rowOffset,
  double horizontalOffset,
  double splitOffset,
});

/// Commit-based reading position, independent of changes above the row.
typedef MobileGitHistoryAnchor = ({
  String? commitId,
  double fraction,
  double headerOffset,
});

typedef MobileGitHistoryViewport = ({
  String query,
  bool showGraph,
  bool fitGraph,
  int firstLane,
  double laneSpacing,
  MobileGitHistoryAnchor anchor,
});

/// A memory-only presentation cache. Cached status, refs and history can be
/// displayed while a new Host read is pending, but never authorize mutations.
/// Connection identity is part of every lookup, even when IDs are reused.
class MobileGitReadCache {
  static const maxEntries = 16;
  static const maxCodeUnits = 1024 * 1024;
  static const maxAge = Duration(minutes: 5);

  MobileGitReadCache({DateTime Function()? now})
    : _now = now ?? DateTime.now,
      graphs = MobileGitGraphCache<MobileGitReadKey>(now: now);
  final DateTime Function() _now;
  final MobileGitGraphCache<MobileGitReadKey> graphs;
  final _entries = <MobileGitReadKey, _GitReadEntry>{};
  final _pending = <MobileGitReadKey, _GitPending>{};

  int get length => _entries.length;

  T? peek<T>(MobileGitReadKey key, Object? source) {
    final entry = _entries.remove(key);
    if (entry == null) return null;
    if (source == null ||
        !identical(entry.source.target, source) ||
        _now().difference(entry.at) > maxAge ||
        entry.value is! T) {
      return null;
    }
    _entries[key] = entry;
    return entry.value as T;
  }

  /// Only initial, read-only loads may join another identical initial load.
  /// Explicit refresh or post-mutation reads always supersede older work.
  Future<T> load<T extends Object>(
    MobileGitReadKey key,
    Object source,
    Future<T> Function() read, {
    bool joinInitial = false,
    bool discardOnError = false,
  }) {
    final pending = _pending[key];
    if (joinInitial &&
        pending != null &&
        pending.initial &&
        identical(pending.source.target, source) &&
        pending.future is Future<T>) {
      return pending.future as Future<T>;
    }
    return _start(
      key,
      source,
      read,
      initial: joinInitial,
      discardOnError: discardOnError,
    );
  }

  Future<T> _start<T extends Object>(
    MobileGitReadKey key,
    Object source,
    Future<T> Function() read, {
    bool initial = false,
    bool discardOnError = false,
    Object? extensionBase,
    Object? pageIdentity,
  }) {
    final token = Object();
    final future = Future<T>.sync(read).then(
      (value) {
        if (identical(_pending[key]?.token, token)) {
          _pending.remove(key);
          // An LRU eviction, expiration or replacement can remove the base
          // without retiring this pending token. Never resurrect that base.
          if (extensionBase == null ||
              _isCurrentBase(key, source, extensionBase)) {
            remember(key, source, value);
          }
        }
        return value;
      },
      onError: (Object error, StackTrace trace) {
        if (identical(_pending[key]?.token, token)) {
          _pending.remove(key);
          if (discardOnError) _entries.remove(key);
        }
        Error.throwWithStackTrace(error, trace);
      },
    );
    // Bound the registry as well as the snapshot cache; evicting an in-flight
    // read only prevents it from publishing, never cancels the caller.
    _pending.remove(key);
    _pending[key] = _GitPending(
      WeakReference(source),
      token,
      future,
      initial,
      extensionBase,
      pageIdentity,
    );
    while (_pending.length > maxEntries) {
      _pending.remove(_pending.keys.first);
    }
    return future;
  }

  /// A page may extend the shared cache only while its exact base is still
  /// current. A newer refresh, eviction, invalidation or memory clear must
  /// not be undone by a late page from a different screen. Callers may opt
  /// into sharing the in-flight page by supplying its complete request
  /// identity (for history: cursor offset, fingerprint and requested limit).
  Future<T> extend<T extends Object>(
    MobileGitReadKey key,
    Object source,
    T previous,
    Future<T> Function() read, {
    Object? pageIdentity,
  }) {
    if (!_isCurrentBase(key, source, previous)) {
      return Future<T>.sync(read);
    }
    final pending = _pending[key];
    if (pending != null) {
      if (pageIdentity != null &&
          pending.pageIdentity == pageIdentity &&
          identical(pending.source.target, source) &&
          identical(pending.extensionBase, previous) &&
          pending.future is Future<T>) {
        return pending.future as Future<T>;
      }
      // Do not supersede a refresh or a different page. The local reader
      // can still finish independently, without publishing to shared cache.
      return Future<T>.sync(read);
    }
    return _start(
      key,
      source,
      read,
      extensionBase: previous,
      pageIdentity: pageIdentity,
    );
  }

  bool _isCurrentBase(MobileGitReadKey key, Object source, Object previous) {
    final entry = _entries[key];
    return entry != null &&
        identical(entry.source.target, source) &&
        identical(entry.value, previous) &&
        _now().difference(entry.at) <= maxAge;
  }

  void remember(MobileGitReadKey key, Object source, Object value) {
    // Viewport records are immutable value snapshots. Repeated anchor
    // notifications can refresh recency/expiry without allocating an entry
    // or recalculating the cache budget.
    final saved = _entries[key];
    if (value is MobileGitHistoryViewport &&
        saved != null &&
        identical(saved.source.target, source) &&
        saved.value == value) {
      saved.at = _now();
      if (_entries.keys.last != key) {
        _entries.remove(key);
        _entries[key] = saved;
      }
      return;
    }
    _entries.remove(key);
    final cost = _cost(value);
    if (cost == null || cost > maxCodeUnits) return;
    _entries[key] = _GitReadEntry(WeakReference(source), value, cost, _now());
    while (_entries.length > maxEntries ||
        _entries.values.fold<int>(0, (sum, entry) => sum + entry.cost) >
            maxCodeUnits) {
      _entries.remove(_entries.keys.first);
    }
  }

  static int? _cost(Object value) {
    if (value is MobileGitHistoryViewport) {
      final anchor = value.anchor;
      if (value.query.length > 1024 ||
          value.firstLane < 0 ||
          value.firstLane >= MobileGitGraphBuilder.maxLanes ||
          !value.laneSpacing.isFinite ||
          value.laneSpacing < 4 ||
          value.laneSpacing > 16 ||
          (anchor.commitId != null &&
              (anchor.commitId!.isEmpty || anchor.commitId!.length > 128)) ||
          !anchor.fraction.isFinite ||
          anchor.fraction < 0 ||
          anchor.fraction > 1 ||
          !anchor.headerOffset.isFinite ||
          anchor.headerOffset < 0 ||
          anchor.headerOffset > 100000) {
        return null;
      }
      return 192 + value.query.length + (anchor.commitId?.length ?? 0);
    }
    if (value is MobileGitPatchViewport) {
      if (value.query.length > 1024 ||
          value.match < 0 ||
          !value.rowOffset.isFinite ||
          value.rowOffset < 0 ||
          !value.horizontalOffset.isFinite ||
          value.horizontalOffset < 0 ||
          !value.splitOffset.isFinite ||
          value.splitOffset < 0) {
        return null;
      }
      return 192 + value.query.length;
    }
    if (value is MobileGitDiffVisit) {
      return value.path.length <= 4096 ? 128 + value.path.length : null;
    }
    if (value is MobileWorkspaceFileDiff) {
      if (value.patch.length > 256 * 1024) return null;
      return 256 +
          value.patch.length +
          value.relativePath.length +
          (value.area?.length ?? 0);
    }
    if (value is MobileWorkspaceGitRevisionPatch) {
      if (value.patch.length > 256 * 1024) return null;
      return 256 +
          value.patch.length +
          value.relativePath.length +
          (value.baseCommit?.length ?? 0) +
          value.targetCommit.length +
          (value.selectedTag?.name.length ?? 0);
    }
    if (value is MobileWorkspaceGitStatus) {
      if (value.items.length > 200) return null;
      return value.items.fold<int>(
        128,
        (sum, row) => sum + row.relativePath.length + row.status.length + 64,
      );
    }
    if (value is MobileLocalBranchCatalog) {
      final rows = [...value.items, ...?value.remoteItems];
      if (rows.length > 1024) return null;
      return rows.fold<int>(
        256,
        (sum, row) =>
            sum +
            row.name.length +
            row.oid.length +
            (row.upstream?.length ?? 0) +
            (row.workspaceId?.length ?? 0) +
            (row.workspaceName?.length ?? 0) +
            128,
      );
    }
    if (value is MobileWorkspaceGitHistory) {
      if (value.commits.length > 1000 || value.refs.length > 1024) return null;
      final commits = value.commits.fold<int>(
        256,
        (sum, row) =>
            sum +
            row.id.length +
            row.summary.length +
            row.message.length +
            row.author.length +
            row.parents.fold<int>(0, (n, p) => n + p.length + 16) +
            128,
      );
      return value.refs.fold<int>(
        commits,
        (sum, row) => sum + row.name.length + row.commitId.length + 64,
      );
    }
    return null;
  }

  void invalidate(MobileGitReadKey key) {
    _entries.remove(key);
    _pending.remove(key);
    graphs.invalidate(key);
  }

  /// A text save changes the mutable working tree/status, not committed
  /// history or reading positions. Retire pending mutable reads too.
  void invalidateWorkingTree(String host, String workspace) {
    bool affected(MobileGitReadKey key) =>
        key.host == host &&
        key.workspace == workspace &&
        (key.view == 'status' || key.view == 'workingTreePatch');
    _entries.removeWhere((key, _) => affected(key));
    _pending.removeWhere((key, _) => affected(key));
  }

  void forgetHost(String host) {
    graphs.invalidateWhere((key) => key.host == host);
    _entries.removeWhere((key, _) => key.host == host);
    _pending.removeWhere((key, _) => key.host == host);
  }

  void invalidateWorkspace(String host, String workspace) {
    graphs.invalidateWhere(
      (key) => key.host == host && key.workspace == workspace,
    );
    _entries.removeWhere(
      (key, _) => key.host == host && key.workspace == workspace,
    );
    _pending.removeWhere(
      (key, _) => key.host == host && key.workspace == workspace,
    );
  }

  void clear() {
    _entries.clear();
    _pending.clear();
    graphs.clear();
  }
}

/// Reuse the identity of unchanged rows, never stale permissions or metadata.
MobileWorkspaceGitStatus reuseMobileGitStatusRows(
  MobileWorkspaceGitStatus? previous,
  MobileWorkspaceGitStatus fresh,
) {
  if (previous == null || identical(previous, fresh)) return fresh;
  final byPath = {for (final row in previous.items) row.relativePath: row};
  return MobileWorkspaceGitStatus(
    items: List.unmodifiable(
      fresh.items.map((row) {
        final old = byPath[row.relativePath];
        return old != null &&
                old.status == row.status &&
                old.staged == row.staged &&
                old.unstaged == row.unstaged &&
                old.untracked == row.untracked
            ? old
            : row;
      }),
    ),
    truncated: fresh.truncated,
    detachedHead: fresh.detachedHead,
    checkoutSupported: fresh.checkoutSupported,
  );
}

MobileLocalBranchCatalog reuseMobileGitBranchRows(
  MobileLocalBranchCatalog? previous,
  MobileLocalBranchCatalog fresh,
) {
  if (previous == null ||
      identical(previous, fresh) ||
      previous.workspaceId != fresh.workspaceId ||
      previous.projectId != fresh.projectId ||
      previous.instanceId != fresh.instanceId) {
    return fresh;
  }
  List<MobileLocalBranch> reuse(
    List<MobileLocalBranch> old,
    List<MobileLocalBranch> rows,
  ) {
    final byName = {for (final row in old) row.name: row};
    return [
      for (final row in rows)
        if (byName[row.name] case final saved? when saved.matches(row))
          saved
        else
          row,
    ];
  }

  return MobileLocalBranchCatalog(
    workspaceId: fresh.workspaceId,
    projectId: fresh.projectId,
    instanceId: fresh.instanceId,
    branch: fresh.branch,
    headOid: fresh.headOid,
    operationInProgress: fresh.operationInProgress,
    truncated: fresh.truncated,
    items: reuse(previous.items, fresh.items),
    remoteItems: fresh.remoteItems == null
        ? null
        : reuse(previous.remoteItems ?? const [], fresh.remoteItems!),
    remoteTruncated: fresh.remoteTruncated,
    remoteActions: fresh.remoteActions,
  );
}

/// Reuse immutable commit rows only when a fresh authoritative page matches.
/// Refs, cursors and permissions always come from the fresh response.
MobileWorkspaceGitHistory reuseMobileGitHistoryRows(
  MobileWorkspaceGitHistory? previous,
  MobileWorkspaceGitHistory fresh,
) {
  if (previous == null ||
      previous.branchScope != fresh.branchScope ||
      !sameMobileGitBranch(previous.selectedBranch, fresh.selectedBranch) ||
      !sameMobileGitTag(previous.selectedTag, fresh.selectedTag) ||
      previous.commits.length != fresh.commits.length) {
    return fresh;
  }
  for (var i = 0; i < fresh.commits.length; i++) {
    final a = previous.commits[i], b = fresh.commits[i];
    if (a.id != b.id ||
        a.summary != b.summary ||
        a.message != b.message ||
        a.author != b.author ||
        a.timestamp != b.timestamp ||
        !listEquals(a.parents, b.parents)) {
      return fresh;
    }
  }
  return MobileWorkspaceGitHistory(
    branch: fresh.branch,
    commits: previous.commits,
    branchScope: fresh.branchScope,
    refs: fresh.refs,
    truncated: fresh.truncated,
    paged: fresh.paged,
    selectedBranch: fresh.selectedBranch,
    selectedTag: fresh.selectedTag,
    nextCursor: fresh.nextCursor,
    snapshot: fresh.snapshot,
    detachedHead: fresh.detachedHead,
    checkoutSupported: fresh.checkoutSupported,
  );
}

class _GitReadEntry {
  _GitReadEntry(this.source, this.value, this.cost, this.at);
  final WeakReference<Object> source;
  final Object value;
  final int cost;
  DateTime at;
}

class _GitPending {
  const _GitPending(
    this.source,
    this.token,
    this.future,
    this.initial,
    this.extensionBase,
    this.pageIdentity,
  );
  final WeakReference<Object> source;
  final Object token;
  final Future<Object> future;
  final bool initial;
  final Object? extensionBase;
  final Object? pageIdentity;
}

final mobileGitReadCacheProvider = Provider<MobileGitReadCache>((ref) {
  final cache = MobileGitReadCache();
  final observer = _GitMemoryObserver(cache);
  WidgetsBinding.instance.addObserver(observer);
  ref.onDispose(() {
    WidgetsBinding.instance.removeObserver(observer);
    cache.clear();
  });
  return cache;
});

class _GitMemoryObserver with WidgetsBindingObserver {
  _GitMemoryObserver(this.cache);
  final MobileGitReadCache cache;
  @override
  void didHaveMemoryPressure() => cache.clear();
}
