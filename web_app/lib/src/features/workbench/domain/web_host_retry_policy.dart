import 'package:alera_mobile/remote_client.dart';

/// Keeps a browser reconnecting across temporary relay registration gaps.
class WebHostRetryPolicy {
  bool _afterConnectionLoss = false;

  void connected() => _afterConnectionLoss = false;

  /// The Host had accepted this browser, so why the connection ended says
  /// nothing about the next one. A real refusal shows when it is opened.
  void connectionLost(Object error) {
    _afterConnectionLoss = error is! RuntimeConnectionReplaced;
  }

  bool shouldRetry(Object error) {
    if (isRetryableHostFailure(error)) return true;
    // A Host that is being replaced can refuse for a moment in many ways. Only
    // the account and a newer connection have the last word.
    return _afterConnectionLoss &&
        error is! RuntimeConnectionReplaced &&
        !(error is AleraCloudException &&
            (error.statusCode == 401 || error.statusCode == 403));
  }
}
