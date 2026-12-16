import 'dart:async';

/// Retain only the latest badge reconciliation per loaded directory, not a
/// callback (and its old listing) for every event during a slow Git scan.
/// The Git snapshot loader exposes at most one active and one trailing scan.
final class WorkspaceExplorerGitBadgeQueue {
  WorkspaceExplorerGitBadgeQueue({
    required this.reconcileAll,
    this.maxPendingDirectories = 256,
  }) : assert(maxPendingDirectories > 0);

  final Future<void> Function() reconcileAll;
  final int maxPendingDirectories;
  final _pending =
      <String, ({Future<void> scan, Future<void> Function() apply})>{};
  final _waiting = <Future<void>>{};
  int _generation = 0;
  bool _running = false;
  bool _overflow = false;

  int get pendingDirectoryCount => _pending.length;
  int get waitingScanCount => _waiting.length;

  void enqueue(String path, Future<void> scan, Future<void> Function() apply) {
    if (!_overflow) {
      _pending[path] = (scan: scan, apply: apply);
      if (_pending.length > maxPendingDirectories) {
        // Drop retained listings and reconcile loaded directories once after
        // the outstanding scans settle; never silently lose a badge update.
        _pending.clear();
        _overflow = true;
      }
    }
    if (_waiting.add(scan)) {
      final generation = _generation;
      void complete() {
        if (generation != _generation) return;
        _waiting.remove(scan);
        _drain();
      }

      unawaited(
        scan.then<void>(
          (_) => complete(),
          onError: (Object _, StackTrace _) {
            complete();
          },
        ),
      );
    }
  }

  void remove(String path) => _pending.remove(path);

  void _drain() {
    if (_running) return;
    _running = true;
    unawaited(_run(_generation));
  }

  Future<void> _run(int generation) async {
    try {
      while (generation == _generation) {
        if (_overflow) {
          if (_waiting.isNotEmpty) return;
          _overflow = false;
          try {
            await reconcileAll();
          } catch (_) {
            // A later watcher notification can recover.
          }
          continue;
        }
        String? ready;
        for (final entry in _pending.entries) {
          if (!_waiting.contains(entry.value.scan)) {
            ready = entry.key;
            break;
          }
        }
        if (ready == null) return;
        final next = _pending.remove(ready)!;
        try {
          await next.apply();
        } catch (_) {
          // A failed directory must not strand other ready directories.
        }
      }
    } finally {
      if (generation == _generation) _running = false;
    }
  }

  /// Retire all payloads even if old Git I/O never finishes.
  void clear() {
    _generation++;
    _pending.clear();
    _waiting.clear();
    _overflow = false;
    _running = false;
  }
}
