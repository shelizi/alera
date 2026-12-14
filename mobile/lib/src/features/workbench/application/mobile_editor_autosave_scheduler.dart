import 'dart:async';

/// One idle deadline per mounted editor. Canceling never submits or retries a
/// write. The caller rechecks file identity, composition and visibility at fire.
class MobileEditorAutosaveScheduler {
  Timer? _timer;
  bool _disposed = false;

  void schedule(Duration delay, void Function() onIdle) {
    cancel();
    if (_disposed) return;
    _timer = Timer(delay, () {
      _timer = null;
      if (!_disposed) onIdle();
    });
  }

  void cancel() {
    _timer?.cancel();
    _timer = null;
  }

  void dispose() {
    _disposed = true;
    cancel();
  }
}
