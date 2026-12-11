import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';

/// The Host admits one live filename cursor per connection. Serializing
/// operations on that connection prevents a new start overtaking a delayed
/// cancellation or an earlier start whose session ID is not known yet.
class _ConnectionSearchQueue {
  Future<void> _tail = Future.value();
  MobileWorkspaceFilenameCursorSearch? owner;

  Future<T> run<T>(Future<T> Function() operation) {
    final result = _tail.then((_) => operation());
    _tail = result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }
}

class MobileWorkspaceFilenameCursorSearch {
  MobileWorkspaceFilenameCursorSearch({
    required this.client,
    required this.workspaceId,
    required this.query,
    required this.showHidden,
    this.fresh = false,
  }) : _queue = _queues[client] ??= _ConnectionSearchQueue();

  static final _queues = Expando<_ConnectionSearchQueue>();
  final MobileWorkspaceFilenameCursorClient client;
  final String workspaceId;
  final String query;
  final bool showHidden;
  final bool fresh;
  final _ConnectionSearchQueue _queue;
  MobileWorkspaceFilenameCursorPage? _page;
  final Set<String> _seen = {};
  bool _closed = false;
  bool _loading = false;
  int _resultCount = 0;

  bool get hasMore => !_closed && (_page?.hasMore ?? true);

  Future<void> _release() async {
    final session = _page?.sessionId;
    _page = null;
    if (identical(_queue.owner, this)) _queue.owner = null;
    if (session != null) {
      try {
        await client.cancelWorkspaceFilenameCursor(session);
      } on Object {
        // The Host also releases disconnected and expired sessions.
      }
    }
  }

  Future<void> close() {
    _closed = true;
    _seen.clear();
    return _queue.run(_release);
  }

  Future<List<MobileWorkspaceDirectoryEntry>> next({
    required bool Function() isCurrent,
  }) async {
    if (_loading) throw StateError('Filename search is already loading.');
    if (!hasMore || !isCurrent()) return const [];
    _loading = true;
    try {
      return await _queue.run(() async {
        bool current() => !_closed && isCurrent();
        if (!current()) return const <MobileWorkspaceDirectoryEntry>[];
        final owner = _queue.owner;
        if (owner != null && !identical(owner, this)) {
          owner._closed = true;
          owner._seen.clear();
          await owner._release();
        }
        if (!current()) return const <MobileWorkspaceDirectoryEntry>[];
        _queue.owner = this;
        try {
          final previous = _page;
          final page = previous == null
              ? await client.startWorkspaceFilenameCursor(
                  workspaceId: workspaceId,
                  query: query,
                  showHidden: showHidden,
                  fresh: fresh,
                )
              : await client.nextWorkspaceFilenameCursor(previous);
          _page = page;
          if (!current()) {
            _closed = true;
            await _release();
            return const <MobileWorkspaceDirectoryEntry>[];
          }
          if (page.workspaceId != workspaceId ||
              page.query != query ||
              page.showHidden != showHidden ||
              page.page != (previous == null ? 0 : previous.page + 1) ||
              (previous != null &&
                  (page.sessionId != previous.sessionId ||
                      page.scannedDirectories < previous.scannedDirectories ||
                      page.scannedEntries < previous.scannedEntries)) ||
              page.items.length > maxMobileFilenameCursorPageEntries ||
              _resultCount + page.items.length > page.scannedEntries ||
              page.items.any((entry) => !_seen.add(entry.relativePath))) {
            throw const FormatException(
              'Invalid or duplicate filename search results',
            );
          }
          _resultCount += page.items.length;
          if (!page.hasMore) {
            // Host has released the scan state; its last-page replay expires
            // or is replaced by the next start. Do not add a final RPC.
            _closed = true;
            _page = null;
            _seen.clear();
            if (identical(_queue.owner, this)) _queue.owner = null;
          }
          return page.items;
        } on Object {
          _closed = true;
          await _release();
          if (!isCurrent()) return const <MobileWorkspaceDirectoryEntry>[];
          rethrow;
        }
      });
    } finally {
      _loading = false;
    }
  }
}
