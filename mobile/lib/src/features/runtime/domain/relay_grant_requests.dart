import 'dart:async';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';

typedef RelayGrantScope = ({String accountId, String runtimeId});

/// One request lane per account/runtime, shared by authorization renewal and
/// connection setup. Never caches grants or shares a token between clients.
/// A cancelled socket's HTTP request may still be finishing; its response
/// (including Retry-After) must be observed before another grant is requested.
final class RelayGrantRequests {
  RelayGrantRequests({Duration Function()? elapsed})
    : _elapsed = elapsed ?? _clock();

  final Duration Function() _elapsed;
  final _lanes = <RelayGrantScope, _GrantLane>{};

  Future<CloudRelayGrant> request(
    RelayGrantScope scope,
    Future<CloudRelayGrant> Function() send,
  ) async {
    final attempt = ConnectionAttempt.current;
    final now = _elapsed();
    _lanes.removeWhere(
      (_, lane) =>
          lane.pending == null && lane.waiters == 0 && lane.retryAt <= now,
    );
    final lane = _lanes.putIfAbsent(scope, _GrantLane.new);
    lane.waiters++;
    try {
      while (lane.pending != null) {
        final pending = lane.pending!;
        if (attempt == null) {
          await pending;
        } else {
          await attempt.wait(pending);
        }
      }
      attempt?.check();
      final remaining = lane.retryAt - _elapsed();
      if (remaining > Duration.zero) {
        throw AleraCloudException(
          'Relay authorization is temporarily rate limited.',
          statusCode: lane.statusCode,
          retryAfter: remaining,
        );
      }
      final completion = Completer<void>();
      lane.pending = completion.future;
      try {
        return await send();
      } on AleraCloudException catch (error) {
        if (isRetryableHostFailure(error)) {
          final delay =
              error.retryAfter ??
              (error.statusCode == 429
                  ? const Duration(seconds: 2)
                  : Duration.zero);
          if (delay > Duration.zero) {
            lane.retryAt = _elapsed() + delay;
            lane.statusCode = error.statusCode ?? 429;
          }
        }
        rethrow;
      } finally {
        lane.pending = null;
        completion.complete();
      }
    } finally {
      lane.waiters--;
      if (lane.pending == null &&
          lane.waiters == 0 &&
          lane.retryAt <= _elapsed()) {
        _lanes.remove(scope);
      }
    }
  }

  static Duration Function() _clock() {
    final clock = Stopwatch()..start();
    return () => clock.elapsed;
  }
}

final class _GrantLane {
  Future<void>? pending;
  int waiters = 0;
  Duration retryAt = Duration.zero;
  int statusCode = 429;
}
