import 'dart:async';

/// Bounds Explorer's native directory and Git-status reads during a burst of
/// file-system events. A watch batch can contain many notifications from one
/// formatter, checkout or build; re-reading the same directories for every
/// notification competes with Editor and Terminal frames on the UI isolate.
class WorkspaceExplorerWatchRefreshQueue {
  WorkspaceExplorerWatchRefreshQueue({
    required this.refresh,
    this.debounce = const Duration(milliseconds: 120),
    this.maxWait = const Duration(milliseconds: 750),
  }) : assert(maxWait > Duration.zero);

  final Future<void> Function(List<String>) refresh;
  final Duration debounce;

  /// A sustained build/formatter stream must not starve Explorer updates
  /// indefinitely by continuously resetting the short quiet-period timer.
  final Duration maxWait;
  final Set<String> _pending = <String>{};
  Timer? _timer;
  Timer? _maxWaitTimer;
  bool _inFlight = false;
  int _generation = 0;
  bool _overdue = false;
  bool _urgent = false;
  bool _disposed = false;

  /// Repeated paths are refreshed once. An immediate recovery refresh bypasses
  /// the debounce, including when it must wait for an in-flight read to finish.
  void enqueue(Iterable<String> directories, {bool immediate = false}) {
    if (_disposed) return;
    _pending.addAll(directories);
    if (_pending.isEmpty) return;
    if (immediate) {
      _urgent = true;
      _drainIfReady();
      return;
    }
    // Once a trailing batch is due, the active read's completion will
    // drain it immediately. More notifications only add pending paths;
    // resetting debounce timers cannot change that deadline.
    if (_urgent || _overdue) return;
    _timer?.cancel();
    _timer = Timer(debounce, _drainIfReady);
    _maxWaitTimer ??= Timer(maxWait, _drainIfReady);
  }

  void _drainIfReady() {
    if (_disposed || _pending.isEmpty) return;
    // Both deadlines are redundant once a pending batch is ready,
    // including while another read is still in flight.
    _timer?.cancel();
    _timer = null;
    _maxWaitTimer?.cancel();
    _maxWaitTimer = null;
    if (_inFlight) {
      _overdue = true;
      return;
    }
    _overdue = false;
    _inFlight = true;
    _urgent = false;
    final batch = List<String>.unmodifiable(_pending);
    _pending.clear();
    unawaited(_run(batch, _generation));
  }

  Future<void> _run(List<String> batch, int generation) async {
    try {
      await refresh(batch);
    } catch (_) {
      // Watcher reads are best-effort; a later batch or explicit refresh can
      // recover without leaving the queue permanently stuck.
    } finally {
      // A workspace switch may already have started a different read.
      // Completion of a retired read cannot clear the newer in-flight flag.
      if (generation == _generation) {
        _inFlight = false;
        if (!_disposed && _pending.isNotEmpty) {
          if (_urgent || _overdue) {
            _drainIfReady();
          } else {
            _timer ??= Timer(debounce, _drainIfReady);
            _maxWaitTimer ??= Timer(maxWait, _drainIfReady);
          }
        }
      }
    }
  }

  /// Retire old workspace reads without awaiting their I/O. The caller must
  /// reject stale results using its own workspace generation guards; this
  /// queue no longer lets a hung old scan block the next workspace.
  void clear() {
    _generation += 1;
    _inFlight = false;
    _timer?.cancel();
    _timer = null;
    _maxWaitTimer?.cancel();
    _maxWaitTimer = null;
    _pending.clear();
    _overdue = false;
    _urgent = false;
  }

  void dispose() {
    _disposed = true;
    clear();
  }
}
