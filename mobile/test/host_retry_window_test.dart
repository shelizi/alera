import 'dart:async';

import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_window.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Cloud Retry-After survives manual and path retry attempts', () {
    var now = Duration.zero;
    final window = HostRetryWindow(elapsed: () => now);
    window.failed(
      const AleraCloudException(
        'busy',
        statusCode: 429,
        retryAfter: Duration(seconds: 90),
      ),
    );
    expect(window.remaining, const Duration(seconds: 90));
    window.manualRetry();
    expect(window.accelerateForPath(), isFalse);
    now += const Duration(seconds: 20);
    expect(window.remaining, const Duration(seconds: 70));
    window.manualRetry();
    expect(window.remaining, const Duration(seconds: 70));
    now += const Duration(seconds: 70);
    expect(window.remaining, Duration.zero);
    window.starting();
    expect(window.error, isNull);
  });

  test('Unstable paths cannot repeatedly bypass backoff', () {
    var now = Duration.zero;
    final window = HostRetryWindow(elapsed: () => now);
    final error = TimeoutException('no path');
    window.failed(error);
    expect(window.accelerateForPath(), isTrue);
    window.starting();
    window.failed(error);
    expect(window.remaining, greaterThanOrEqualTo(const Duration(seconds: 1)));
    expect(window.accelerateForPath(), isFalse);
    now += const Duration(seconds: 2);
    expect(window.accelerateForPath(), isFalse);
    now += const Duration(seconds: 1);
    expect(window.accelerateForPath(), isTrue);
    expect(window.remaining, Duration.zero);
  });

  test('Short lived connections retain backoff until healthy', () {
    var now = Duration.zero;
    final window = HostRetryWindow(elapsed: () => now);
    const error = RuntimeConnectionLost();
    for (var i = 0; i < 6; i++) {
      window.failed(error);
      now += window.remaining;
      window.starting();
    }
    window.failed(error);
    expect(window.remaining, greaterThanOrEqualTo(const Duration(seconds: 15)));
    now += window.remaining;
    window.starting();
    window.healthy();
    window.failed(error);
    expect(window.remaining, lessThanOrEqualTo(const Duration(seconds: 1)));
  });

  test('Retry delay can be injected for fast controller timing tests', () {
    var now = Duration.zero;
    var requestedAttempt = -1;
    var immediate = false;
    final window = HostRetryWindow(
      elapsed: () => now,
      retryDelay: (attempt, _, isImmediate) {
        requestedAttempt = attempt;
        immediate = isImmediate;
        return const Duration(milliseconds: 20);
      },
    );
    window.failed(const RuntimeConnectionLost(), immediate: true);
    expect(requestedAttempt, 0);
    expect(immediate, isTrue);
    expect(window.remaining, const Duration(milliseconds: 20));
    now += const Duration(milliseconds: 20);
    expect(window.remaining, Duration.zero);
  });
}
