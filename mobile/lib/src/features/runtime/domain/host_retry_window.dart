import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';

/// A monotonic retry schedule; lifecycle and wall-clock changes cannot
/// shorten a server-imposed Retry-After.
final class HostRetryWindow {
  HostRetryWindow({Duration Function()? elapsed})
    : _elapsed = elapsed ?? _monotonicClock();

  final Duration Function() _elapsed;
  int _index = 0;
  Duration? _retryAt;
  Duration? _serverRetryAt;
  Duration? _lastPathAcceleration;
  Object? error;

  Duration get remaining {
    final now = _elapsed();
    final local = (_retryAt ?? now) - now;
    final server = (_serverRetryAt ?? now) - now;
    final longest = local > server ? local : server;
    return longest > Duration.zero ? longest : Duration.zero;
  }

  void failed(Object failure, {bool immediate = false}) {
    error = failure;
    if (!isRetryableHostFailure(failure)) {
      _retryAt = null;
      return;
    }
    final now = _elapsed();
    _retryAt = now + hostRetryDelay(_index, failure, immediate: immediate);
    if (_index < 5) _index++;
    if (failure is AleraCloudException) {
      final minimum = failure.retryAfter;
      if (minimum != null && minimum > Duration.zero) {
        final deadline = now + minimum;
        final previous = _serverRetryAt;
        if (previous == null || deadline > previous) {
          _serverRetryAt = deadline;
        }
      }
    }
  }

  /// Explicit Retry can skip local backoff, not a server limit.
  void manualRetry() {
    _retryAt = null;
  }

  /// Flapping paths cannot continuously reset exponential backoff.
  bool accelerateForPath() {
    final failure = error;
    if (failure == null ||
        !isHostReachabilityFailure(normalizeHostConnectionError(failure))) {
      return false;
    }
    final now = _elapsed();
    final previous = _lastPathAcceleration;
    if (previous != null && now - previous < const Duration(seconds: 3)) {
      return false;
    }
    _lastPathAcceleration = now;
    _retryAt = null;
    return true;
  }

  void starting() {
    assert(remaining == Duration.zero);
    _retryAt = null;
    _serverRetryAt = null;
    error = null;
  }

  void healthy() {
    _index = 0;
    _lastPathAcceleration = null;
  }

  static Duration Function() _monotonicClock() {
    final clock = Stopwatch()..start();
    return () => clock.elapsed;
  }
}
