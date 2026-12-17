/// Local, per-host controller lifetime diagnostics. No identities or payloads.
class const HostRecoveryMetrics({
  final int outages = 0,
  final int recoveryAttempts = 0,
  final int recovered = 0,
  final int unsuccessfulAttempts = 0,
  final bool recovering = false,
  final Duration? lastRecovery,
  final Duration? lastProbeRtt,
}) {
  // Only completed recovery attempts enter the denominator.
  double? get recoverySuccessPercent {
    final completed = recovered + unsuccessfulAttempts;
    return completed == 0 ? null : recovered * 100 / completed;
  }
}

/// Starts an outage only when a previously usable connection is lost.
/// Repeated failures within that outage are attempts, not new outages.
final class HostRecoveryTracker {
  HostRecoveryTracker({Duration Function()? elapsed})
    : _elapsed = elapsed ?? _clock();

  final Duration Function() _elapsed;
  int _outages = 0;
  int _attempts = 0;
  int _recovered = 0;
  int _unsuccessful = 0;
  Duration? _outageStarted;
  bool _attempting = false;
  Duration? _lastRecovery;
  Duration? _lastProbeRtt;

  HostRecoveryMetrics get snapshot => HostRecoveryMetrics(
    outages: _outages,
    recoveryAttempts: _attempts,
    recovered: _recovered,
    unsuccessfulAttempts: _unsuccessful,
    recovering: _outageStarted != null,
    lastRecovery: _lastRecovery,
    lastProbeRtt: _lastProbeRtt,
  );

  void lost() {
    _lastProbeRtt = null;
    if (_outageStarted == null) {
      _outageStarted = _elapsed();
      _outages++;
    }
  }

  void attempting() {
    if (_outageStarted != null && !_attempting) {
      _attempting = true;
      _attempts++;
    }
  }

  void unsuccessful() {
    if (!_attempting) return;
    _attempting = false;
    _unsuccessful++;
  }

  void connected() {
    _lastProbeRtt = null;
    final started = _outageStarted;
    if (started == null || !_attempting) return;
    _lastRecovery = _elapsed() - started;
    _outageStarted = null;
    _attempting = false;
    _recovered++;
  }

  void clearLatency() => _lastProbeRtt = null;

  void probeSucceeded(Duration elapsed) {
    _lastProbeRtt = elapsed;
  }

  static Duration Function() _clock() {
    final stopwatch = Stopwatch()..start();
    return () => stopwatch.elapsed;
  }
}
