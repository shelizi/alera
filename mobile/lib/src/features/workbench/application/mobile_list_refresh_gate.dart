import 'dart:async';

/// Fixed refresh window: continuous agent events cannot starve updates.
/// Events during a request trigger one follow-up instead of cancelling it.
class MobileListRefreshGate {
  MobileListRefreshGate(this.refresh);

  static const interval = Duration(milliseconds: 120);
  final void Function() refresh;
  bool _loading = true;
  bool _dirty = false;
  bool _disposed = false;
  Timer? _timer;

  void changed({required bool coalesce}) {
    if (_disposed) return;
    _dirty = true;
    if (_loading) return;
    if (!coalesce) {
      _timer?.cancel();
      _timer = null;
      _flush();
    } else {
      _schedule();
    }
  }

  void settled() {
    if (_disposed) return;
    _loading = false;
    if (_dirty) _schedule();
  }

  void _schedule() {
    _timer ??= Timer(interval, _flush);
  }

  void _flush() {
    _timer = null;
    if (_disposed || _loading || !_dirty) return;
    _dirty = false;
    _loading = true;
    refresh();
  }

  void dispose() {
    _disposed = true;
    _timer?.cancel();
    _timer = null;
  }
}
