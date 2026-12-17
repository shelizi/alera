import 'dart:async';

import 'package:alera/src/rust/api/workspace_files.dart' as native;

typedef _Handle = native.WorkspaceExplorerWatcherHandle;
typedef _Batch = native.WorkspaceExplorerWatchBatch;
typedef _Listener = ({
  void Function(_Batch) onBatch,
  void Function() onAttached,
  void Function() onLost,
});

/// One recursive native watcher per path, shared by active search surfaces.
/// The last lease releases the handle; pending starts cannot resurrect it.
final class WorkspaceSearchWatchPool {
  WorkspaceSearchWatchPool({
    required Future<_Handle> Function({required String workspacePath}) start,
    required Stream<_Batch> Function({required _Handle handle}) events,
    required Future<void> Function({required _Handle handle}) stop,
  }) : _start = start,
       _events = events,
       _stop = stop;

  final Future<_Handle> Function({required String workspacePath}) _start;
  final Stream<_Batch> Function({required _Handle handle}) _events;
  final Future<void> Function({required _Handle handle}) _stop;
  final _entries = <String, _SearchWatchEntry>{};
  bool _disposed = false;

  /// Returns an idempotent release callback. Consumers may join or leave
  /// during callback dispatch without invalidating the other leases.
  void Function() acquire({
    required String workspacePath,
    required void Function(_Batch) onBatch,
    required void Function() onAttached,
    required void Function() onLost,
  }) {
    if (_disposed) return () {};
    final entry = _entries.putIfAbsent(
      workspacePath,
      () => _SearchWatchEntry(this, workspacePath),
    );
    final token = Object();
    entry.listeners[token] = (
      onBatch: onBatch,
      onAttached: onAttached,
      onLost: onLost,
    );
    if (entry.handle != null) {
      scheduleMicrotask(() => entry.listeners[token]?.onAttached());
    } else {
      entry.ensureStarted();
    }
    return () {
      entry.listeners.remove(token);
      if (entry.listeners.isEmpty &&
          identical(_entries[workspacePath], entry)) {
        _entries.remove(workspacePath);
        entry.dispose();
      }
    };
  }

  void dispose() {
    if (_disposed) return;
    _disposed = true;
    for (final entry in _entries.values) {
      entry.dispose();
    }
    _entries.clear();
  }
}

final class _SearchWatchEntry {
  _SearchWatchEntry(this.pool, this.path);

  final WorkspaceSearchWatchPool pool;
  final String path;
  final listeners = <Object, _Listener>{};
  _Handle? handle;
  StreamSubscription<_Batch>? _subscription;
  Timer? _retry;
  bool _starting = false;
  bool _disposed = false;
  int _generation = 0;
  int _failures = 0;

  bool _current(int generation) => !_disposed && generation == _generation;

  void ensureStarted() {
    if (_disposed ||
        _starting ||
        handle != null ||
        _retry != null ||
        _failures > 3) {
      return;
    }
    _starting = true;
    final generation = _generation;
    scheduleMicrotask(() {
      if (_current(generation)) unawaited(_start(generation));
    });
  }

  Future<void> _start(int generation) async {
    try {
      final next = await pool._start(workspacePath: path);
      if (!_current(generation)) {
        await _close(null, next);
        return;
      }
      handle = next;
      _subscription = pool
          ._events(handle: next)
          .listen(
            (batch) {
              if (!_current(generation)) return;
              _failures = 0;
              _dispatch((listener) => listener.onBatch(batch));
            },
            onError: (Object _) => _lost(generation),
            onDone: () => _lost(generation),
          );
      _dispatch((listener) => listener.onAttached());
    } catch (_) {
      _lost(generation);
    } finally {
      if (_current(generation)) _starting = false;
    }
  }

  void _dispatch(void Function(_Listener) callback) {
    for (final token in listeners.keys.toList(growable: false)) {
      final listener = listeners[token];
      if (listener != null) callback(listener);
    }
  }

  void _lost(int generation) {
    if (!_current(generation)) return;
    final hadHandle = handle != null;
    _retire();
    if (hadHandle) _dispatch((listener) => listener.onLost());
    if (_disposed || ++_failures > 3) return;
    _retry = Timer(Duration(milliseconds: 300 * (1 << (_failures - 1))), () {
      _retry = null;
      ensureStarted();
    });
  }

  void _retire() {
    _generation++;
    _starting = false;
    _retry?.cancel();
    _retry = null;
    final subscription = _subscription;
    final retired = handle;
    _subscription = null;
    handle = null;
    unawaited(_close(subscription, retired));
  }

  Future<void> _close(
    StreamSubscription<_Batch>? subscription,
    _Handle? retired,
  ) async {
    try {
      await subscription?.cancel().timeout(const Duration(milliseconds: 300));
    } catch (_) {
      // A slow native teardown must not block a new workspace.
    }
    if (retired != null) {
      try {
        await pool._stop(handle: retired);
      } catch (_) {
        // Generation guards already retired the event stream.
      }
    }
  }

  void dispose() {
    _disposed = true;
    listeners.clear();
    _retire();
  }
}
