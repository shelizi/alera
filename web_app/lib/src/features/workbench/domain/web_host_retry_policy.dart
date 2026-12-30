import 'package:alera_mobile/remote_client.dart';

/// Keeps a browser reconnecting across temporary relay registration gaps.
class WebHostRetryPolicy {
  bool _afterConnectionLoss = false;

  void connected() => _afterConnectionLoss = false;

  void connectionLost(Object error) {
    _afterConnectionLoss =
        error is! RuntimeConnectionReplaced && isRetryableHostFailure(error);
  }

  bool shouldRetry(Object error) {
    if (isRetryableHostFailure(error)) return true;
    return _afterConnectionLoss &&
        error is AleraCloudException &&
        error.code == 'runtime_unavailable';
  }
}
