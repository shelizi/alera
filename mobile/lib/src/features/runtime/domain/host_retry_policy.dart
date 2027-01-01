import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_revocation.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';

const _seconds = [1, 2, 4, 8, 16, 30];

/// What looks permanent often is not: the Host was being replaced, or another
/// network answered for its address. It is asked again, only more rarely.
const _reviewSeconds = [5, 10, 20, 40, 60, 60];

/// Whether the path to the Host failed, and not the Host or the pairing.
bool isRetryableHostFailure(Object error) {
  if (error is http.ClientException) {
    if (looksLikeTransportLoss(error.message)) return true;
    final message = error.message.toLowerCase();
    return !message.contains('certificate') && !message.contains('handshake');
  }
  if (error is AleraCloudException) {
    return error.statusCode == 408 ||
        error.statusCode == 429 ||
        (error.statusCode ?? 0) >= 500;
  }
  if (error is StateError ||
      error is FormatException ||
      error is RelayCryptoException) {
    return false;
  }
  return isHostReachabilityFailure(normalizeHostConnectionError(error));
}

String hostFailureCause(Object error) {
  if (isDeviceRevocation(error)) return 'device_revoked';
  if (error is RelayAccessDenied) return 'relay_not_approved';
  if (error is AccountSignInRequired) return 'sign_in_required';
  if (error is RuntimeConnectionReplaced) return 'connection_replaced';
  if (error is RelayCryptoException) return 'cryptographic_failure';
  if (error is AleraCloudException) {
    return isRetryableHostFailure(error)
        ? 'cloud_unavailable'
        : 'authorization_failed';
  }
  if (error is StateError || error is FormatException) {
    return 'protocol_incompatible';
  }
  return 'transport_unavailable';
}

Duration hostRetryDelay(int attempt, Object error, {bool immediate = false}) {
  if (isDeviceRevocation(error)) return revokedRetryDelay;
  final retryable = isRetryableHostFailure(error);
  final seconds = retryable ? _seconds : _reviewSeconds;
  final milliseconds = seconds[attempt.clamp(0, seconds.length - 1)] * 1000;
  var delay = immediate && retryable && attempt == 0
      ? Duration.zero
      : Duration(
          milliseconds:
              milliseconds ~/ 2 + Random().nextInt(milliseconds ~/ 2 + 1),
        );
  if (error is AleraCloudException &&
      error.retryAfter != null &&
      error.retryAfter! > delay) {
    delay = error.retryAfter!;
  }
  return delay;
}
