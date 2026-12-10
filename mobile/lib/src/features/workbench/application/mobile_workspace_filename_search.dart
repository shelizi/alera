import 'dart:collection';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';

typedef WorkspaceFilenamePageReader =
    Future<MobileWorkspaceDirectoryPage> Function(
      String directory,
      int offset,
      int limit,
    );

/// A bounded, resumable traversal of the workspace directory tree. Each
/// request uses the same verified entry metadata as the ordinary Explorer.
class MobileWorkspaceFilenameSearch {
  MobileWorkspaceFilenameSearch(String query, {required this.read, this.cache})
    : _query = query.toLowerCase(),
      _preferredDirectories = cache?.matchingDirectories(query) ?? const {};

  final WorkspaceFilenamePageReader read;
  final MobileFilenameCacheSession? cache;
  final String _query;
  final Set<String> _preferredDirectories;
  final Queue<(String, int)> _pending = Queue.of([('', 0)]);
  final Queue<(String, int)> _preferred = Queue();
  final Queue<MobileWorkspaceDirectoryEntry> _matches = Queue();
  final Set<String> _seenInDirectory = {};
  List<MobileWorkspaceDirectoryEntry>? _directorySnapshot;
  int _cachedDirectories = 0;
  bool _busy = false;

  bool get _hasDirectories => _pending.isNotEmpty || _preferred.isNotEmpty;
  bool get hasMore => _hasDirectories || _matches.isNotEmpty;
  int get cachedDirectories => _cachedDirectories;

  void _enqueueDirectory(String path) {
    final prefix = '$path/';
    final preferred = _preferredDirectories.any(
      (directory) => directory == path || directory.startsWith(prefix),
    );
    (preferred ? _preferred : _pending).addLast((path, 0));
  }

  Queue<(String, int)> get _nextQueue {
    // Finish an already-started paginated listing before switching queues;
    // the duplicate detection and snapshot accumulator belong to that listing.
    if (_pending.isNotEmpty && _pending.first.$2 > 0) return _pending;
    return _preferred.isNotEmpty ? _preferred : _pending;
  }

  Future<List<MobileWorkspaceDirectoryEntry>> next({
    required bool Function() isCurrent,
    int resultLimit = 50,
    int pageBudget = 8,
  }) async {
    if (_busy) throw StateError('Filename search is already loading.');
    if (resultLimit < 1 || pageBudget < 1) {
      throw ArgumentError('Positive search limits are required.');
    }
    _busy = true;
    try {
      const pageSize = 100;
      var reads = 0;
      var cached = 0;
      // Bound local traversal separately from the network page budget.
      while (reads < pageBudget &&
          cached < 64 &&
          _hasDirectories &&
          _matches.isEmpty &&
          isCurrent()) {
        final queue = _nextQueue;
        final (directory, offset) = queue.first;
        if (offset == 0) {
          final hint = cache?.nonmatchingDirectory(directory, _query);
          if (hint != null) {
            queue.removeFirst();
            for (final entry in hint) {
              if (entry.isDirectory) _enqueueDirectory(entry.relativePath);
            }
            _cachedDirectories++;
            cached++;
            continue;
          }
          _directorySnapshot = cache == null ? null : [];
        }
        reads++;
        final page =
            await (cache?.readPage(
                  directory,
                  offset,
                  pageSize,
                  () => read(directory, offset, pageSize),
                ) ??
                read(directory, offset, pageSize));
        if (!isCurrent()) return const [];
        final prefix = directory.isEmpty ? '' : '$directory/';
        final paths = <String>{};
        if (page.items.length > pageSize ||
            page.nextOffset < offset ||
            (page.hasMore &&
                (page.nextOffset <= offset || page.items.isEmpty)) ||
            page.items.any(
              (entry) =>
                  entry.name.isEmpty ||
                  entry.name == '.' ||
                  entry.name == '..' ||
                  entry.name.contains('/') ||
                  entry.name.contains('\\') ||
                  entry.relativePath != '$prefix${entry.name}' ||
                  entry.sizeBytes < 0 ||
                  _seenInDirectory.contains(entry.relativePath) ||
                  !paths.add(entry.relativePath),
            )) {
          throw const FormatException(
            'Workspace listing changed. Refresh search.',
          );
        }

        queue.removeFirst();
        final snapshot = _directorySnapshot;
        if (snapshot != null) {
          if (snapshot.length + page.items.length >
              MobileWorkspaceFilenameCache.maxDirectoryEntries) {
            _directorySnapshot = null;
          } else {
            snapshot.addAll(page.items);
            if (!page.hasMore) cache?.record(directory, snapshot);
          }
        }
        // Finish paging this directory before descending, to avoid revisiting
        // a page or losing matches when the result limit falls inside a page.
        if (page.hasMore) {
          queue.addFirst((directory, page.nextOffset));
          _seenInDirectory.addAll(paths);
        } else {
          _seenInDirectory.clear();
          _directorySnapshot = null;
        }
        for (final entry in page.items) {
          if (entry.isDirectory) _enqueueDirectory(entry.relativePath);
          if (entry.name.toLowerCase().contains(_query)) {
            _matches.addLast(entry);
          }
        }
      }
      if (!isCurrent()) return const [];
      final results = <MobileWorkspaceDirectoryEntry>[];
      while (_matches.isNotEmpty && results.length < resultLimit) {
        results.add(_matches.removeFirst());
      }
      return results;
    } finally {
      _busy = false;
    }
  }
}
