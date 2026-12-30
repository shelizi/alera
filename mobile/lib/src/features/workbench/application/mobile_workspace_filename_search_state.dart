import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cursor_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_search.dart';

typedef MobileFilenameSearchBatch = ({
  List<MobileWorkspaceDirectoryEntry> items,
  bool hasMore,
});

/// The filename search of one directory browser: what was typed, the wait
/// before it is sent, the running search and the hints shown until the Host
/// answered. The screen keeps the verified results, because they share the
/// list with the folder contents.
class MobileWorkspaceFilenameSearchState {
  MobileWorkspaceFilenameSearchState({
    required MobileWorkspaceFilenameCache cache,
    required MobileFilenameScope Function() scope,
    this.typingDelay = const Duration(milliseconds: 180),
  }) : _cache = cache,
       _scope = scope;

  final MobileWorkspaceFilenameCache _cache;
  final MobileFilenameScope Function() _scope;
  final Duration typingDelay;

  Timer? _typing;
  String _query = '';
  bool _pending = false;
  bool _pageLoading = false;
  MobileWorkspaceFilenameSearch? _traversal;
  MobileWorkspaceFilenameCursorSearch? _cursor;
  List<MobileWorkspaceDirectoryEntry> _preview = const [];

  String get query => _query;
  bool get active => _query.isNotEmpty;
  bool get valid => isValidQuery(_query);

  /// True from the first letter until the search may start. An invalid query
  /// stays pending, because it is never sent.
  bool get pending => _pending;
  bool get pageLoading => _pageLoading;

  /// Cached names. They are hints and never allow a file action.
  List<MobileWorkspaceDirectoryEntry> get preview => _preview;
  bool get hasMore => _cursor?.hasMore ?? _traversal?.hasMore ?? false;
  int get cachedDirectories => _traversal?.cachedDirectories ?? 0;

  static bool isValidQuery(String query) =>
      utf8.encode(query).length <= 256 &&
      !RegExp(r'[\x00-\x1f\x7f-\x9f/\\]').hasMatch(query);

  List<MobileWorkspaceDirectoryEntry> _cached(Object? source) =>
      source == null || !valid
      ? const []
      : _cache.preview(_scope(), source, _query);

  /// Ends the running search and waits for more typing. [onReady] is called
  /// once the query may be sent, and never for an empty or invalid one.
  void change(
    String query, {
    required Object? source,
    required void Function() onReady,
  }) {
    _typing?.cancel();
    _query = query;
    drop();
    _preview = _cached(source);
    _pending = query.isNotEmpty;
    _pageLoading = false;
    if (query.isEmpty || !valid) return;
    _typing = Timer(typingDelay, () {
      _pending = false;
      onReady();
    });
  }

  void clear() {
    _typing?.cancel();
    _query = '';
    _pending = false;
    _pageLoading = false;
    drop();
    _preview = const [];
  }

  /// Starts over from the first results.
  void restart({required Object? source, required bool fresh}) {
    drop();
    _pageLoading = false;
    _preview = fresh ? const [] : _cached(source);
  }

  void startPage() => _pageLoading = true;

  void finishPage() => _pageLoading = false;

  /// Forgets the running search and releases it on the Host.
  void drop() {
    final cursor = _cursor;
    _cursor = null;
    _traversal = null;
    if (cursor != null) unawaited(cursor.close());
  }

  /// The hints have to go as soon as real results or a final answer exist.
  void settle({required bool hasResults, required bool hasMore}) {
    if (hasResults || !hasMore) _preview = const [];
  }

  void dropPreview() => _preview = const [];

  void invalidateCache() {
    final (host, workspace, _) = _scope();
    _cache.invalidateWorkspace(host, workspace);
    _preview = const [];
  }

  /// Reads the next results. A search stays with the way it began: the Host
  /// cursor, or a walk through the folders for a Host without one.
  Future<MobileFilenameSearchBatch> next({
    required MobileWorkspaceFilenameCursorClient client,
    required WorkspaceFilenamePageReader readFolder,
    required bool fresh,
    required bool Function() isCurrent,
  }) async {
    final scope = _scope();
    final (_, workspaceId, showHidden) = scope;
    if (_cursor != null ||
        (_traversal == null &&
            client.supportsWorkspaceFilenameCursor &&
            (!fresh || client.supportsWorkspaceFilenameRefresh))) {
      final search = _cursor ??= MobileWorkspaceFilenameCursorSearch(
        client: client,
        workspaceId: workspaceId,
        query: _query,
        showHidden: showHidden,
        fresh: fresh,
      );
      final items = await search.next(isCurrent: isCurrent);
      return (items: items, hasMore: search.hasMore);
    }
    final search = _traversal ??= MobileWorkspaceFilenameSearch(
      _query,
      cache: fresh ? null : _cache.session(scope, client),
      read: readFolder,
    );
    final items = await search.next(isCurrent: isCurrent);
    return (items: items, hasMore: search.hasMore);
  }

  void dispose() {
    _typing?.cancel();
    drop();
  }
}
