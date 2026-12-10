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
    : _query = query.toLowerCase();

  final WorkspaceFilenamePageReader read;
  final MobileFilenameCacheSession? cache;
  final String _query;
  final Queue<(String, int)> _pending = Queue.of([('', 0)]);
  final Queue<MobileWorkspaceDirectoryEntry> _matches = Queue();
  final Set<String> _seenInDirectory = {};
  List<MobileWorkspaceDirectoryEntry>? _directorySnapshot;
  int _cachedDirectories = 0;
  bool _busy = false;

  bool get hasMore => _pending.isNotEmpty || _matches.isNotEmpty;
  int get cachedDirectories => _cachedDirectories;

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
          _pending.isNotEmpty &&
          _matches.isEmpty &&
          isCurrent()) {
        final (directory, offset) = _pending.first;
        if (offset == 0) {
          final hint = cache?.nonmatchingDirectory(directory, _query);
          if (hint != null) {
            _pending.removeFirst();
            for (final entry in hint) {
              if (entry.isDirectory) _pending.addLast((entry.relativePath, 0));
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

        _pending.removeFirst();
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
          _pending.addFirst((directory, page.nextOffset));
          _seenInDirectory.addAll(paths);
        } else {
          _seenInDirectory.clear();
          _directorySnapshot = null;
        }
        for (final entry in page.items) {
          if (entry.isDirectory) _pending.addLast((entry.relativePath, 0));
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
