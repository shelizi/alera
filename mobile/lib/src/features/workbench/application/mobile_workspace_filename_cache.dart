import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

typedef MobileFilenameScope = (String host, String workspace, bool showHidden);
typedef _WorkspaceKey = (String, String);
typedef _DirectoryKey = (MobileFilenameScope, String);
typedef _PageKey = (MobileFilenameScope, String, int, int);

class _DirectorySnapshot {
  _DirectorySnapshot(this.source, this.entries, this.at, this.cost);
  final WeakReference<Object> source;
  final List<MobileWorkspaceDirectoryEntry> entries;
  final Duration at;
  final int cost;
}

class _PendingPage {
  _PendingPage(this.source, this.future);
  final WeakReference<Object> source;
  final Future<MobileWorkspaceDirectoryPage> future;
}

/// Query-independent, memory-only directory index. Cached entries are hints,
/// never authority for file actions. Only complete listings may skip a scan.
class MobileWorkspaceFilenameCache {
  MobileWorkspaceFilenameCache({Duration Function()? now})
    : _now = now ?? _monotonicClock();

  static Duration Function() _monotonicClock() {
    final clock = Stopwatch()..start();
    return () => clock.elapsed;
  }

  static const ttl = Duration(seconds: 20);
  static const maxDirectories = 128;
  static const maxEntries = 6000;
  static const maxDirectoryEntries = 1000;
  static const maxCodeUnits = 1024 * 1024;
  static const maxPendingPages = 32;
  static const maxWorkspaceTokens = 256;

  final Duration Function() _now;
  final _directories = <_DirectoryKey, _DirectorySnapshot>{};
  final _pending = <_PageKey, _PendingPage>{};
  final _workspaceTokens = <_WorkspaceKey, Object>{};
  int _entries = 0;
  int _cost = 0;

  int get directoryCount => _directories.length;
  int get entryCount => _entries;
  int get codeUnits => _cost;

  MobileFilenameCacheSession session(MobileFilenameScope scope, Object source) {
    final key = (scope.$1, scope.$2);
    final token = _workspaceTokens.remove(key) ?? Object();
    _workspaceTokens[key] = token;
    while (_workspaceTokens.length > maxWorkspaceTokens) {
      final oldest = _workspaceTokens.keys.first;
      _workspaceTokens.remove(oldest);
      _pending.removeWhere((key, _) => (key.$1.$1, key.$1.$2) == oldest);
    }
    return MobileFilenameCacheSession._(this, scope, source, token);
  }

  bool _current(MobileFilenameScope scope, Object token) =>
      identical(_workspaceTokens[(scope.$1, scope.$2)], token);

  bool _fresh(_DirectorySnapshot item, Object source) =>
      identical(item.source.target, source) && _now() - item.at < ttl;

  void _remove(_DirectoryKey key) {
    final item = _directories.remove(key);
    if (item != null) {
      _entries -= item.entries.length;
      _cost -= item.cost;
    }
  }

  _DirectorySnapshot? _get(
    MobileFilenameScope scope,
    Object source,
    String directory,
  ) {
    final key = (scope, directory);
    final item = _directories[key];
    if (item == null) return null;
    if (!_fresh(item, source)) {
      _remove(key);
      return null;
    }
    _directories.remove(key);
    _directories[key] = item;
    return item;
  }

  List<MobileWorkspaceDirectoryEntry> preview(
    MobileFilenameScope scope,
    Object source,
    String query, {
    int limit = 50,
  }) {
    if (query.isEmpty || limit <= 0) return const [];
    final needle = query.toLowerCase();
    final results = <MobileWorkspaceDirectoryEntry>[];
    for (final key in _directories.keys.toList().reversed) {
      if (key.$1 != scope) continue;
      final item = _directories[key];
      if (item == null) continue;
      if (!_fresh(item, source)) {
        _remove(key);
        continue;
      }
      for (final entry in item.entries) {
        if (entry.name.toLowerCase().contains(needle)) {
          results.add(entry);
          if (results.length >= limit) return results;
        }
      }
    }
    return results;
  }

  /// A match must be read from the Host again before it becomes actionable.
  List<MobileWorkspaceDirectoryEntry>? nonmatchingDirectory(
    MobileFilenameScope scope,
    Object source,
    String directory,
    String query, {
    required Object revision,
  }) {
    if (!_current(scope, revision)) return null;
    final item = _get(scope, source, directory);
    if (item == null ||
        item.entries.any((entry) => entry.name.toLowerCase().contains(query))) {
      return null;
    }
    return item.entries;
  }

  void record(
    MobileFilenameScope scope,
    Object source,
    String directory,
    List<MobileWorkspaceDirectoryEntry> entries, {
    required Object revision,
  }) {
    if (!_current(scope, revision)) return;
    final key = (scope, directory);
    _remove(key);
    if (scope.$1.isEmpty ||
        scope.$1.length > 512 ||
        scope.$2.isEmpty ||
        scope.$2.length > 512 ||
        directory.length > 4096 ||
        entries.length > maxDirectoryEntries) {
      return;
    }
    final prefix = directory.isEmpty ? '' : '$directory/';
    final paths = <String>{};
    var cost = directory.length + 128;
    for (final entry in entries) {
      if (entry.name.isEmpty ||
          entry.name == '.' ||
          entry.name == '..' ||
          entry.name.contains('/') ||
          entry.name.contains('\\') ||
          entry.name.contains(':') ||
          entry.name.contains('\u0000') ||
          entry.relativePath != '$prefix${entry.name}' ||
          entry.relativePath.length > 4096 ||
          entry.sizeBytes < 0 ||
          !paths.add(entry.relativePath)) {
        return;
      }
      cost += entry.name.length + entry.relativePath.length + 64;
      if (cost > maxCodeUnits) return;
    }
    _directories[key] = _DirectorySnapshot(
      WeakReference(source),
      List.unmodifiable(entries),
      _now(),
      cost,
    );
    _entries += entries.length;
    _cost += cost;
    while (_directories.length > maxDirectories ||
        _entries > maxEntries ||
        _cost > maxCodeUnits) {
      _remove(_directories.keys.first);
    }
  }

  /// Coalesce overlapping reads when a user changes the query during an RPC.
  /// Invalidation detaches pending requests so old replies cannot seed a cache.
  Future<MobileWorkspaceDirectoryPage> readPage(
    MobileFilenameScope scope,
    Object source,
    String directory,
    int offset,
    int limit, {
    required Object revision,
    required Future<MobileWorkspaceDirectoryPage> Function() read,
  }) {
    if (!_current(scope, revision)) return Future.sync(read);
    final key = (scope, directory, offset, limit);
    final existing = _pending[key];
    if (existing != null && identical(existing.source.target, source)) {
      return existing.future;
    }
    if (_pending.length >= maxPendingPages) return Future.sync(read);
    final future = Future<MobileWorkspaceDirectoryPage>.sync(read);
    final item = _PendingPage(WeakReference(source), future);
    _pending[key] = item;
    return future.whenComplete(() {
      if (identical(_pending[key], item)) _pending.remove(key);
    });
  }

  void invalidateWorkspace(String host, String workspace) {
    _workspaceTokens.remove((host, workspace));
    for (final key in _directories.keys.toList()) {
      if (key.$1.$1 == host && key.$1.$2 == workspace) _remove(key);
    }
    // Only the affected workspace's sessions and pending requests are stale.
    _pending.removeWhere(
      (key, _) => key.$1.$1 == host && key.$1.$2 == workspace,
    );
  }

  void clear() {
    _workspaceTokens.clear();
    _directories.clear();
    _pending.clear();
    _entries = 0;
    _cost = 0;
  }
}

class MobileFilenameCacheSession {
  MobileFilenameCacheSession._(
    this._cache,
    this._scope,
    this._source,
    this._revision,
  );

  final MobileWorkspaceFilenameCache _cache;
  final MobileFilenameScope _scope;
  final Object _source;
  final Object _revision;

  /// Matching directory paths are traversal-order hints, not permission to
  /// read a directory that has not been reached from the workspace root.
  Set<String> matchingDirectories(String query) {
    if (!_cache._current(_scope, _revision)) return const {};
    return {
      for (final entry in _cache.preview(_scope, _source, query))
        entry.relativePath.contains('/')
            ? entry.relativePath.substring(
                0,
                entry.relativePath.lastIndexOf('/'),
              )
            : '',
    };
  }

  List<MobileWorkspaceDirectoryEntry>? nonmatchingDirectory(
    String directory,
    String query,
  ) => _cache.nonmatchingDirectory(
    _scope,
    _source,
    directory,
    query,
    revision: _revision,
  );

  void record(String directory, List<MobileWorkspaceDirectoryEntry> entries) =>
      _cache.record(_scope, _source, directory, entries, revision: _revision);

  Future<MobileWorkspaceDirectoryPage> readPage(
    String directory,
    int offset,
    int limit,
    Future<MobileWorkspaceDirectoryPage> Function() read,
  ) => _cache.readPage(
    _scope,
    _source,
    directory,
    offset,
    limit,
    revision: _revision,
    read: read,
  );
}
