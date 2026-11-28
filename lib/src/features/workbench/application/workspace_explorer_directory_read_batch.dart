import 'dart:async';

typedef WorkspaceExplorerDirectoryReadKey = ({
  int generation,
  String workspacePath,
  String relativePath,
  bool hideIgnored,
  bool hideHidden,
});

/// Share only reads that have not started. Once a listing is dispatched,
/// later callers must receive a fresh filesystem read, even if the previous
/// one is blocked. Scope retirement cancels queued work without awaiting IO.
final class WorkspaceExplorerDirectoryReadBatch {
  final _pending = <WorkspaceExplorerDirectoryReadKey, Completer<void>>{};

  Future<void> request(
    WorkspaceExplorerDirectoryReadKey key,
    Future<void> Function() read,
  ) {
    final pending = _pending[key];
    if (pending != null) return pending.future;

    final completion = Completer<void>();
    _pending[key] = completion;
    scheduleMicrotask(() {
      if (!identical(_pending[key], completion)) return;
      _pending.remove(key);
      completion.complete(Future<void>.sync(read));
    });
    return completion.future;
  }

  void clear() {
    for (final completion in _pending.values) {
      completion.complete();
    }
    _pending.clear();
  }
}
