import 'package:alera_mobile/src/features/runtime/domain/host_recovery_metrics.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'Initial connection and intentional reconnect do not count as outage',
    () {
      final tracker = HostRecoveryTracker();
      tracker.attempting();
      tracker.unsuccessful();
      tracker.attempting();
      tracker.connected();
      tracker.attempting();
      tracker.connected();
      expect(tracker.snapshot.outages, 0);
      expect(tracker.snapshot.recoveryAttempts, 0);
      expect(tracker.snapshot.recoverySuccessPercent, isNull);
    },
  );

  test(
    'Recovery spans retry waits and failed attempts using monotonic time',
    () {
      var now = Duration.zero;
      final tracker = HostRecoveryTracker(elapsed: () => now);
      tracker.connected();
      tracker.probeSucceeded(const Duration(milliseconds: 35));
      tracker.lost();
      tracker.lost();
      expect(tracker.snapshot.lastProbeRtt, isNull);
      expect(tracker.snapshot.outages, 1);
      tracker.attempting();
      tracker.attempting();
      expect(tracker.snapshot.recoverySuccessPercent, isNull);
      now = const Duration(seconds: 2);
      tracker.unsuccessful();
      tracker.unsuccessful();
      expect(tracker.snapshot.recoverySuccessPercent, 0);
      now = const Duration(seconds: 5);
      tracker.attempting();
      now = const Duration(milliseconds: 7250);
      tracker.connected();
      tracker.connected();
      final result = tracker.snapshot;
      expect(result.recoveryAttempts, 2);
      expect(result.unsuccessfulAttempts, 1);
      expect(result.recovered, 1);
      expect(result.recoverySuccessPercent, 50);
      expect(result.lastRecovery, now);
      expect(result.recovering, isFalse);
    },
  );

  test('Latency can be invalidated without discarding recovery history', () {
    final tracker = HostRecoveryTracker();
    tracker.probeSucceeded(const Duration(milliseconds: 8));
    final previous = tracker.snapshot;
    tracker.clearLatency();
    expect(previous.lastProbeRtt, const Duration(milliseconds: 8));
    expect(tracker.snapshot.lastProbeRtt, isNull);
    tracker.probeSucceeded(const Duration(milliseconds: 20));
    tracker.connected();
    expect(tracker.snapshot.lastProbeRtt, isNull);
  });
}
